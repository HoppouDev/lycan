//! Finds where people were, and builds voxels of it, one order after the other.

use std::num::NonZero;
use std::ops::ControlFlow;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, LazyLock, PoisonError, RwLock, Weak};
use std::thread::available_parallelism;
use std::time::Instant;

use bevy::prelude::*;
use bevy::render::renderer::{RenderDevice, RenderQueue};
use lycan_recording::{Captures, MapId, Recording};
use lycan_render::{Look, Rays, Textures};
use lycan_volume::{Area, Build, Grid, SCALE, Voxels};
use rayon::{ThreadPool, ThreadPoolBuilder};

use super::{News, Order};
use crate::settings::Detail;

/// Says that there is nothing to build voxels from.
const EMPTY: &str =
    "Nobody was here long enough to show anything. Open another recording with Ctrl+O.";

/// Is how many times longer everything is kept than it took, until new places count as well.
const REST: u32 = 100;
/// Is the same while voxels are hidden, when only the view of everything needs the places.
const LONG_REST: u32 = 1000;
/// Is how many cores there are for each one that works while nobody waits.
///
/// The running game needs all others.
const CORES: usize = 4;

/// Knows the part of the map where people were, which stays the same until it changes.
#[derive(Clone, Debug, Resource)]
pub(crate) struct Places(pub(crate) Arc<Area>);

/// Has voxels that are ready to be shown, and is missing while they are hidden.
#[derive(Clone, Debug, Resource)]
pub(crate) struct Built {
    pub(crate) textures: Textures,
    pub(crate) build: Build,
    grid: Grid,
    /// Is how many bricks the textures have on each axis.
    bricks: UVec3,
    /// Belongs to the thread, which only locks them while it adds something.
    ///
    /// It lets go of them before it builds all of them again, because both would take twice the
    /// memory.
    pub(crate) voxels: Weak<RwLock<Voxels>>,
}

impl Built {
    /// Returns the levels that get the first and the last color.
    ///
    /// In 2D, colors stand for the time in whole columns.
    pub(crate) fn ends(&self, look: Look) -> [f32; 2] {
        match look {
            Look::Flat => self.build.columns,
            Look::Surface | Look::Fog => self.build.voxels,
        }
    }

    /// Returns what a camera needs to know about the voxels.
    pub(crate) fn rays(&self, look: Look) -> Rays {
        let [cold, hot] = self.ends(look);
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
}

/// Is everything that voxels are built from.
#[derive(Clone, Debug)]
pub(super) struct Job {
    pub(super) recording: Arc<Recording>,
    /// Has the captures of earlier recordings.
    pub(super) older: Arc<Captures>,
    pub(super) map: MapId,
    /// Is missing while nobody wants to see voxels.
    pub(super) order: Option<Order>,
    /// Says whether someone waits for the voxels.
    pub(super) is_awaited: bool,
    /// Is the opening that it belongs to.
    pub(super) opening: u32,
}

impl Job {
    /// Returns the recording with older captures in front, which copies all of them.
    fn all(&self) -> Arc<Recording> {
        match self.older.is_empty() {
            true => Arc::clone(&self.recording),
            false => Arc::new(self.recording.after(&self.older)),
        }
    }
}

/// Is where people were in a recording, which may have grown since.
struct Search {
    opening: u32,
    /// Is how many captures the recording had.
    captures: usize,
    /// Is when to search again if it has more of them.
    due: Instant,
    /// Is missing when nobody was anywhere for long enough.
    places: Option<Places>,
}

impl Search {
    /// Returns whether this is still good enough for a job.
    fn is_enough(&self, job: &Job) -> bool {
        self.captures == job.recording.len() || Instant::now() < self.due
    }
}

/// Has the voxels of one detail, in memory and on the graphics card.
struct Shape {
    detail: Detail,
    area: Arc<Area>,
    /// Is how many captures of the recording are in it.
    captures: usize,
    textures: Textures,
    voxels: Arc<RwLock<Voxels>>,
}

impl Shape {
    /// Builds the voxels of an order, and copies what changed to the graphics card.
    fn build(&mut self, job: &Job, order: &Order, queue: &RenderQueue) -> Built {
        // Another thread only reads, so it can't leave anything half done.
        let mut voxels = self.voxels.write().unwrap_or_else(PoisonError::into_inner);
        let captures = self.captures..job.recording.len();
        self.captures = captures.end;
        voxels.grow(&job.recording, job.map, &self.area, captures);
        let build = voxels.build(&order.choice, order.reach);
        self.textures.update(&voxels, &build, queue);
        Built {
            textures: self.textures.clone(),
            build,
            grid: *voxels.grid(),
            bricks: voxels.bricks(),
            voxels: Arc::downgrade(&self.voxels),
        }
    }
}

/// Works on a few cores, or on all of them without these.
fn on<R: Send>(few: Option<&ThreadPool>, work: impl FnOnce() -> R + Send) -> R {
    match few {
        Some(few) => few.install(work),
        None => work(),
    }
}

/// Does every job until nobody listens any more.
pub(super) fn build(
    orders: &Receiver<Job>,
    device: &RenderDevice,
    queue: &RenderQueue,
    tell: impl Fn((Option<u32>, News)) -> ControlFlow<()>,
) {
    let cores = available_parallelism().map_or(1, NonZero::get);
    let few = ThreadPoolBuilder::new().num_threads(cores.div_ceil(CORES));
    let few = few.build().ok();
    let mut last: Option<Search> = None;
    let mut shape: Option<Shape> = None;
    while let Ok(job) = orders.recv() {
        // Only the newest order counts, because dragging gives many.
        let job = orders.try_iter().last().unwrap_or(job);
        let start = Instant::now();
        let all = LazyLock::new(|| job.all());
        last = last.filter(|last| last.opening == job.opening);
        // The view of a map only starts when its places are known.
        let few = (few.as_ref()).filter(|_| last.is_some() && !job.is_awaited);
        let is_known = last.as_ref().is_some_and(|last| last.is_enough(&job));
        let mut search = match last.take() {
            Some(last) if is_known => last,
            last => {
                let area = on(few, || Area::find(&all, job.map));
                let is_same = |places: &Places| area.as_ref() == Some(&*places.0);
                let same = last.and_then(|last| last.places).filter(is_same);
                let places = same.or_else(|| area.map(|area| Places(Arc::new(area))));
                let news = match &places {
                    Some(places) => News::Found(places.clone()),
                    None => News::Failed(EMPTY.to_owned()),
                };
                if tell((Some(job.opening), news)).is_break() {
                    return;
                }
                Search {
                    opening: job.opening,
                    captures: job.recording.len(),
                    due: start,
                    places,
                }
            }
        };
        shape = match (&job.order, &search.places) {
            (Some(order), Some(Places(area))) => {
                let is_same =
                    |shape: &Shape| shape.detail == order.detail && Arc::ptr_eq(&shape.area, area);
                let mut shape = shape.filter(is_same).unwrap_or_else(|| {
                    let voxel = order.detail.voxel();
                    let voxels = on(few, || Voxels::new(&all, job.map, area, voxel));
                    Shape {
                        detail: order.detail,
                        area: Arc::clone(area),
                        captures: job.recording.len(),
                        textures: Textures::new(&voxels, device),
                        voxels: Arc::new(RwLock::new(voxels)),
                    }
                });
                let built = on(few, || shape.build(&job, order, queue));
                if tell((Some(job.opening), News::Built(Box::new(built)))).is_break() {
                    return;
                }
                Some(shape)
            }
            _ => None,
        };
        if !is_known {
            let rest = if job.order.is_some() { REST } else { LONG_REST };
            search.due = Instant::now() + start.elapsed() * rest;
        }
        last = Some(search);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;

    use lycan_recording::Moment;
    use lycan_recording::samples::recording;
    use lycan_volume::Choice;

    use super::*;
    use crate::stage::Stage;
    use crate::viewer::ViewerPlugin;

    const HERE: Vec3 = Vec3::ZERO;
    const THERE: Vec3 = Vec3::new(20.0, 0.0, 0.0);

    /// Returns a job for someone who is always here, and someone who comes there after 5 seconds.
    fn job(captures: u32) -> Job {
        let everyone = [(0, HERE), (1, THERE)];
        let captures = (0..captures).map(|index| {
            let count = if index < 100 { 1 } else { 2 };
            (u64::from(index) * 50, 0, &everyone[..count])
        });
        Job {
            recording: Arc::new(recording(&captures.collect::<Vec<_>>())),
            older: Arc::default(),
            map: MapId::default(),
            order: Some(Order {
                detail: Detail::Coarse,
                reach: 1,
                choice: Choice {
                    time: Moment::BEGIN..Moment::MAX,
                    players: None,
                },
            }),
            is_awaited: false,
            opening: 0,
        }
    }

    #[test]
    #[ignore = "needs a graphics card"]
    fn voxels_grow_with_the_recording_and_new_places_follow_later() {
        let mut stage = Stage::new(ViewerPlugin { source: None });
        let device = stage.world().resource::<RenderDevice>().clone();
        let queue = stage.world().resource::<RenderQueue>().clone();
        let (orders, ordered) = mpsc::channel();
        let (sender, news) = mpsc::channel();
        thread::spawn(move || {
            build(&ordered, &device, &queue, |(_, news)| {
                sender
                    .send(news)
                    .map_or(ControlFlow::Break(()), ControlFlow::Continue)
            });
        });
        let build = |captures| {
            orders.send(job(captures)).unwrap();
            let built = news.iter().find_map(|news| match news {
                News::Built(built) => Some(built),
                _ => None,
            });
            let link = built.unwrap().voxels;
            let voxels = link.upgrade().unwrap();
            let levels = [HERE, THERE].map(|place| voxels.read().unwrap().level(place));
            (link, levels)
        };
        let (voxels, [before, _]) = build(100);
        let (grown, [here, there]) = build(200);
        assert!(voxels.ptr_eq(&grown), "everything was built again");
        assert!(here > before && before > 0.0, "{before} became {here}");
        assert!(there <= 0.0, "nobody was there before");

        let start = Instant::now();
        let mut later = (201..)
            .map(build)
            .skip_while(|(_, [_, there])| *there <= 0.0);
        let (fresh, _) = later.next().unwrap();
        assert!(!voxels.ptr_eq(&fresh));
        assert_eq!(voxels.strong_count(), 0, "the old ones still take memory");
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "this takes too long"
        );
    }
}
