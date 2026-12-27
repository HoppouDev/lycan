//! Reads a recording and builds its voxels in the background, so that the view never stops.

use std::ops::ControlFlow;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::thread;
use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy::render::renderer::{RenderDevice, RenderQueue};
use lycan_recording::Recording;
use lycan_recording::format::Entry;

use super::area::Area;
use super::stays::{Choice, Grid};
use super::textures::Textures;
use super::tree::{SIDE, Tree};
use super::voxels::{Build, SCALE, Voxels};
use crate::live::{self, Ticket};
use crate::recording::Opened;
use crate::render::Rays;

/// Is the least time between two builds for what happened meanwhile in the running game.
const GROWTH: Duration = Duration::from_secs(5);
/// Is how many times longer that is than building takes, which leaves the processor to the game.
const REST: u32 = 10;

/// Is how fine voxels are.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Reflect)]
pub(crate) enum Detail {
    Coarse,
    #[default]
    Medium,
    Fine,
}

impl Detail {
    /// Returns the side of a voxel in meters.
    pub(crate) fn voxel(self) -> f32 {
        match self {
            Detail::Coarse => 0.25,
            Detail::Medium => 0.125,
            Detail::Fine => 0.0625,
        }
    }
}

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
    /// Is the folder of a recording and one of its maps, or nothing for the one with the most time.
    Folder(PathBuf, Option<u32>),
    /// Is the running game.
    Live,
    /// Is a recording in memory, and one of its maps.
    Map(PathBuf, Arc<Recording>, u32),
}

/// Has voxels that are ready to be shown.
#[derive(Clone, Debug, Resource)]
pub(crate) struct Built {
    pub(crate) textures: Textures,
    pub(crate) build: Build,
    grid: Grid,
    /// Is how many bricks the textures have on each axis.
    bricks: UVec3,
    tree: Arc<Tree>,
    /// Is only locked by the thread while it builds the next ones.
    pub(crate) voxels: Arc<RwLock<Voxels>>,
}

impl Built {
    /// Returns what a camera needs to know about the voxels.
    ///
    /// In 2D, colors stand for the time in whole columns.
    pub(crate) fn rays(&self, is_flat: bool) -> Rays {
        let [cold, hot] = self.build.ends(is_flat);
        Rays {
            low: self.grid.low,
            voxel: self.grid.voxel,
            blocks: self.grid.blocks,
            bricks: self.bricks,
            cold,
            hot,
            scale: SCALE,
            step: self.build.step,
            ..default()
        }
    }

    /// Returns the middle of each brick in meters.
    pub(crate) fn places(&self) -> impl Iterator<Item = Vec3> {
        let brick = self.grid.voxel * SIDE as f32;
        let places = self.tree.places.iter();
        places.map(move |place| self.grid.low + (place.as_vec3() + 0.5) * brick)
    }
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
    Built(Box<Built>),
}

/// Is everything that voxels are built from.
#[derive(Clone, Debug)]
struct Job {
    recording: Arc<Recording>,
    /// Has the captures of earlier recordings.
    older: Arc<Vec<Entry>>,
    map: u32,
    order: Order,
    /// Is the opening that it belongs to.
    opening: u32,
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
    /// Is how long to wait before voxels are built again only because the game went on.
    pause: Duration,
    /// Says whether the last order is not finished yet.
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

    /// Orders voxels, unless they are the same as last time.
    pub(crate) fn order(&mut self, order: Order, opened: &Opened) {
        let last = self.last.as_ref();
        let is_other = last.is_none_or(|(last, _)| last.order != order);
        let has_grown = last.is_none_or(|(last, time)| {
            time.elapsed() >= self.pause && !Arc::ptr_eq(&last.recording, &opened.recording)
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
        // Nobody waits for voxels that only grow.
        self.is_busy |= is_other && is_sent;
        self.last = Some((job, Instant::now()));
    }

    /// Forgets the last order and its voxels, because it was about another map.
    pub(crate) fn start_over(&mut self) {
        self.last = None;
        self.is_busy = false;
        self.opening += 1;
    }

    /// Returns whether an order is not finished yet.
    pub(crate) fn is_busy(&self) -> bool {
        self.is_busy
    }

    /// Returns the next news, if there are any.
    pub(crate) fn news(&mut self) -> Option<News> {
        let news = self.news.get_mut().unwrap_or_else(PoisonError::into_inner);
        let is_current = |opening: Option<u32>| opening.is_none_or(|it| it == self.opening);
        let (opening, news) = news.try_iter().find(|(opening, _)| is_current(*opening))?;
        // Every answer ends an order, also one that nothing could be built.
        if let (Some(_), Some((_, time))) = (opening, &self.last) {
            self.is_busy = false;
            self.pause = GROWTH.max(time.elapsed() * REST);
        }
        Some(news)
    }
}

/// Reads a recording, or follows the running game until nobody listens any more.
fn read(source: Source, tell: impl Fn(News) -> ControlFlow<()> + Clone + Send + 'static) {
    let opened = match source {
        Source::Live => return live::follow(tell),
        Source::Folder(folder, map) => Opened::open(folder, map),
        Source::Map(folder, recording, map) => Opened::new(folder, recording, map, None),
    };
    // Nobody has to listen, because this is all.
    let _ = tell(match opened {
        Ok(opened) => News::Opened(opened),
        Err(e) => News::Failed(format!(
            "Can't open the recording: {e}. Open another one with Ctrl+O."
        )),
    });
}

/// Has the captures to build voxels from, and the part of the map where they are.
struct Ground {
    /// Is the recording of the order, without older captures.
    recording: Arc<Recording>,
    all: Arc<Recording>,
    area: Area,
}

impl Ground {
    fn new(job: &Job) -> Option<Self> {
        let recording = Arc::clone(&job.recording);
        let all = match job.older.is_empty() {
            true => Arc::clone(&recording),
            // Both parts were read before, so they fit together.
            false => Arc::new(recording.after(&job.older).ok()?),
        };
        let area = Area::find(&all, job.map)?;
        Some(Ground {
            recording,
            all,
            area,
        })
    }
}

/// Builds the voxels of every order until nobody listens any more.
fn build(
    orders: &Receiver<Job>,
    device: &RenderDevice,
    queue: &RenderQueue,
    tell: impl Fn((Option<u32>, News)) -> ControlFlow<()>,
) {
    let mut ground: Option<Ground> = None;
    let mut current: Option<(Detail, Textures, Arc<RwLock<Voxels>>)> = None;
    while let Ok(job) = orders.recv() {
        // Only the newest order counts, because dragging gives many.
        let job = orders.try_iter().last().unwrap_or(job);
        let opening = Some(job.opening);
        let is_same = |ground: &Ground| Arc::ptr_eq(&ground.recording, &job.recording);
        if !ground.as_ref().is_some_and(is_same) {
            ground = Ground::new(&job);
            current = None;
        }
        let Some(ground) = &ground else {
            let text =
                "Nobody was here long enough to show anything. Open another recording with Ctrl+O.";
            if tell((opening, News::Failed(text.to_owned()))).is_break() {
                return;
            }
            continue;
        };
        let order = job.order;
        current = current.filter(|(detail, ..)| *detail == order.detail);
        let (_, textures, voxels) = current.get_or_insert_with(|| {
            let voxels = Voxels::new(&ground.all, job.map, &ground.area, order.detail.voxel());
            let textures = Textures::new(&voxels, device);
            (order.detail, textures, Arc::new(RwLock::new(voxels)))
        });
        // Another thread only reads, so it can't leave anything half done.
        let mut locked = voxels.write().unwrap_or_else(PoisonError::into_inner);
        let build = locked.build(&order.choice, order.reach);
        textures.update(&locked, &build.changed, queue);
        let (grid, bricks, tree) = (locked.grid, locked.bricks, Arc::clone(&locked.tree));
        drop(locked);
        let built = Built {
            textures: textures.clone(),
            build,
            grid,
            bricks,
            tree,
            voxels: Arc::clone(voxels),
        };
        if tell((opening, News::Built(Box::new(built)))).is_break() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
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
    fn an_order_also_ends_when_nothing_could_be_built() {
        let (mut workshop, sender) = workshop();
        let job = Job {
            recording: Arc::default(),
            older: Arc::default(),
            map: 0,
            order: Order {
                detail: Detail::Coarse,
                reach: 1,
                choice: Choice {
                    time: 0..1,
                    players: None,
                },
            },
            opening: 0,
        };
        workshop.last = Some((job, Instant::now()));
        workshop.is_busy = true;
        sender.send((None, News::Waiting(String::new()))).unwrap();
        assert!(workshop.news().is_some() && workshop.is_busy());
        sender.send((Some(0), News::Failed(String::new()))).unwrap();
        assert!(workshop.news().is_some() && !workshop.is_busy());
    }
}
