//! Reads a recording and builds its voxels in the background, so that the view never stops.

mod build;
mod film;
mod follow;
mod older;
mod summary;

use std::ops::ControlFlow;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy::render::renderer::{RenderDevice, RenderQueue};
use lycan_recording::{MapId, Recording};
use lycan_volume::Choice;

pub(crate) use self::build::{Built, Places};
use self::build::{Job, build};
use self::summary::Ticket;
use crate::recording::{MapChoice, Opened};
use crate::settings::Detail;

/// Is the least time between two builds for what happened meanwhile in the running game.
const GROWTH: Duration = Duration::from_secs(5);
/// Is how many times longer that is than building takes, which leaves the processor to the game.
pub(super) const REST: u32 = 10;
/// Is the same while voxels are hidden, because only the view of everything needs the places then.
///
/// Finding them takes all cores, so this is still a few percent of one.
const LONG_REST: u32 = 1000;

/// Says which voxels to build.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Order {
    pub(crate) detail: Detail,
    /// Is how many voxels time spreads in each direction.
    pub(crate) reach: usize,
    pub(crate) choice: Choice,
}

/// Is where a recording comes from.
#[derive(Clone, Debug)]
pub(crate) enum Source {
    /// Is the folder of a recording and one of its maps.
    Folder(PathBuf, MapChoice),
    /// Is the running game.
    Live,
    /// Is a recording in memory, and one of its maps.
    Map(PathBuf, Arc<Recording>, MapId),
}

/// Tells what happened in the background.
#[derive(Debug)]
pub(crate) enum News {
    Opened(Opened),
    /// Has more of the running game than before. Dropping the ticket asks for the next one.
    Grown(Opened, Ticket),
    /// Says what has to happen before the running game can be shown.
    Waiting(String),
    /// Says why a recording can't be shown.
    Failed(String),
    /// Says where people were, which comes before any voxels.
    Found(Places),
    Built(Box<Built>),
}

/// Gives orders to the threads that work on a recording.
///
/// They end when this is dropped.
#[derive(Debug, Resource)]
pub(crate) struct Workshop {
    orders: Sender<Job>,
    /// Is never locked for long, but lets other threads see this.
    ///
    /// News about an order come with the opening that it belongs to.
    news: Mutex<Receiver<(Option<u32>, News)>>,
    /// Is the last order and when it was given, which spares giving the same one again.
    last: Option<(Job, Instant)>,
    /// Is how long to wait before anything is done again only because the game went on.
    pause: Duration,
    /// Says whether the voxels of the last order are not finished yet.
    is_busy: bool,
    /// Counts how often a recording or another map was opened.
    opening: u32,
}

impl Workshop {
    /// Starts to work on a recording. `wake` is called with each news.
    pub(crate) fn open(
        source: Source,
        device: RenderDevice,
        queue: RenderQueue,
        wake: impl Fn() + Clone + Send + 'static,
    ) -> Self {
        let (orders, ordered) = mpsc::channel();
        let (sender, news) = mpsc::channel();
        let tell = move |news| match sender.send(news) {
            Ok(()) => {
                wake();
                ControlFlow::Continue(())
            }
            // Nobody listens any more when another recording was opened meanwhile.
            Err(_) => ControlFlow::Break(()),
        };
        let teller = tell.clone();
        thread::spawn(move || read(source, move |news| tell((None, news))));
        thread::spawn(move || build(&ordered, &device, &queue, teller));
        Workshop {
            orders,
            news: Mutex::new(news),
            last: None,
            pause: GROWTH,
            is_busy: false,
            opening: 0,
        }
    }

    /// Orders voxels or none, unless they are the same as last time.
    pub(crate) fn order(&mut self, order: Option<Order>, opened: &Opened) {
        let last = self.last.as_ref();
        let is_other = last.is_none_or(|(last, _)| last.order != order);
        let has_grown = last.is_none_or(|(last, time)| {
            // Nothing was built since the voxels were hidden, so they start with all there is.
            let is_due = time.elapsed() >= self.pause || last.order.is_none() && order.is_some();
            is_due && !Arc::ptr_eq(&last.recording, &opened.recording)
        });
        if !is_other && !has_grown {
            return;
        }
        let job = match last {
            Some((last, _)) if !has_grown => Job {
                order,
                ..last.clone()
            },
            _ => Job {
                recording: Arc::clone(&opened.recording),
                older: (opened.live.as_ref())
                    .map(|live| Arc::clone(&live.older))
                    .unwrap_or_default(),
                map: opened.map,
                order,
                opening: self.opening,
            },
        };
        let is_sent = self.orders.send(job.clone()).is_ok();
        // Nobody waits for voxels that only grow, or that are hidden.
        self.is_busy = is_sent && job.order.is_some() && (is_other || self.is_busy);
        self.last = Some((job, Instant::now()));
    }

    /// Forgets the last order and its voxels, because it was about another map.
    pub(crate) fn start_over(&mut self) {
        self.last = None;
        self.is_busy = false;
        self.opening += 1;
    }

    /// Returns whether someone waits for voxels.
    pub(crate) fn is_busy(&self) -> bool {
        self.is_busy
    }

    /// Returns the next news, if there are any.
    pub(crate) fn news(&mut self) -> Option<News> {
        let news = self.news.get_mut().unwrap_or_else(PoisonError::into_inner);
        let is_current = |opening: Option<u32>| opening.is_none_or(|it| it == self.opening);
        let (opening, news) = news.try_iter().find(|(opening, _)| is_current(*opening))?;
        if let (Some(_), Some((job, time))) = (opening, &self.last) {
            let rest = if job.order.is_some() { REST } else { LONG_REST };
            // Every other answer ends an order, also one that nothing could be built.
            if job.order.is_none() || !matches!(news, News::Found(_)) {
                self.is_busy = false;
                self.pause = GROWTH.max(time.elapsed() * rest);
            }
        }
        Some(news)
    }
}

/// Reads a recording, or follows the running game until nobody listens any more.
fn read(source: Source, tell: impl Fn(News) -> ControlFlow<()> + Clone + Send + 'static) {
    let opened = match source {
        Source::Live => return follow::follow(tell),
        Source::Folder(folder, map) => Opened::open(folder, map),
        Source::Map(folder, recording, map) => Opened::new(folder, recording, map),
    };
    // Nobody has to listen, because this is all.
    let _ = tell(match opened {
        Ok(opened) => News::Opened(opened),
        Err(e) => News::Failed(format!(
            "Can't open the recording: {e}. Open another one with Ctrl+O."
        )),
    });
}

#[cfg(test)]
mod tests {
    use lycan_recording::Moment;
    use lycan_recording::samples::recording;
    use lycan_volume::Area;

    use super::*;

    /// Returns a workshop without any threads, and where its news come from.
    fn workshop() -> (Workshop, Sender<(Option<u32>, News)>) {
        let (sender, news) = mpsc::channel();
        let workshop = Workshop {
            orders: mpsc::channel().0,
            news: Mutex::new(news),
            last: None,
            pause: GROWTH,
            is_busy: false,
            opening: 0,
        };
        (workshop, sender)
    }

    /// Returns a recording of someone who stands still for a second.
    fn open() -> Opened {
        let someone = [(0, Vec3::ZERO)];
        let recording = recording(&[(0, 0, &someone), (1000, 0, &someone)]);
        Opened::new(PathBuf::new(), Arc::new(recording), MapId::default()).unwrap()
    }

    fn order() -> Order {
        Order {
            detail: Detail::Coarse,
            reach: 1,
            choice: Choice {
                time: Moment::BEGIN..Moment::MAX,
                players: None,
            },
        }
    }

    #[test]
    fn what_was_built_for_an_earlier_recording_is_left_out() {
        let (mut workshop, sender) = workshop();
        let tell = |opening, text: &str| {
            let news = News::Failed(text.to_owned());
            sender.send((opening, news)).unwrap();
        };
        workshop.start_over();
        tell(Some(0), "old");
        tell(None, "read");
        tell(Some(1), "new");
        let texts: Vec<String> = std::iter::from_fn(|| workshop.news())
            .map(|news| match news {
                News::Failed(text) => text,
                _ => String::new(),
            })
            .collect();
        assert_eq!(texts, ["read", "new"]);
    }

    #[test]
    fn an_order_only_ends_with_voxels_or_when_nothing_could_be_built() {
        let (mut workshop, sender) = workshop();
        let opened = open();
        let places = Places(Arc::new(Area::find(&opened.recording, opened.map).unwrap()));
        let (orders, ordered) = mpsc::channel();
        workshop.orders = orders;
        workshop.order(Some(order()), &opened);
        for news in [News::Waiting(String::new()), News::Found(places)] {
            let opening = matches!(news, News::Found(_)).then_some(0);
            sender.send((opening, news)).unwrap();
            assert!(workshop.news().is_some() && workshop.is_busy());
        }
        sender.send((Some(0), News::Failed(String::new()))).unwrap();
        assert!(workshop.news().is_some() && !workshop.is_busy());

        // Nobody waits for voxels that were hidden meanwhile.
        for order in [None, Some(order()), None] {
            let is_shown = order.is_some();
            workshop.order(order, &opened);
            assert_eq!(workshop.is_busy(), is_shown);
        }
        let jobs = ordered.try_iter().map(|job| job.order.is_some());
        assert_eq!(jobs.collect::<Vec<_>>(), [true, false, true, false]);
    }

    #[test]
    fn hidden_voxels_can_wait_but_show_everything_once_they_are_ordered() {
        let (mut workshop, _sender) = workshop();
        let (orders, ordered) = mpsc::channel();
        workshop.orders = orders;
        let [old, new] = [open(), open()];
        for (order, opened) in [(None, &old), (None, &new), (Some(order()), &new)] {
            workshop.order(order, opened);
        }
        let jobs: Vec<Job> = ordered.try_iter().collect();
        assert_eq!(jobs.len(), 2);
        assert!(Arc::ptr_eq(&jobs[1].recording, &new.recording));
    }
}
