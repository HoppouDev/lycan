//! Finds where people were, and builds voxels of it, one order after the other.

use std::cell::LazyCell;
use std::ops::ControlFlow;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, PoisonError, RwLock};

use bevy::prelude::*;
use bevy::render::renderer::{RenderDevice, RenderQueue};
use lycan_recording::{Captures, MapId, Recording};
use lycan_render::{Look, Rays, Textures};
use lycan_volume::{Area, Build, Grid, SCALE, Voxels};

use super::{News, Order};
use crate::settings::Detail;

/// Says that there is nothing to build voxels from.
const EMPTY: &str =
    "Nobody was here long enough to show anything. Open another recording with Ctrl+O.";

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
    /// Is only locked by the thread while it builds the next ones.
    pub(crate) voxels: Arc<RwLock<Voxels>>,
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

/// Has the voxels of one detail, in memory and on the graphics card.
struct Shape {
    detail: Detail,
    textures: Textures,
    voxels: Arc<RwLock<Voxels>>,
}

impl Shape {
    fn new(voxels: Voxels, detail: Detail, device: &RenderDevice) -> Self {
        Shape {
            detail,
            textures: Textures::new(&voxels, device),
            voxels: Arc::new(RwLock::new(voxels)),
        }
    }

    /// Builds the voxels of an order, and copies what changed to the graphics card.
    fn build(&mut self, order: &Order, queue: &RenderQueue) -> Built {
        // Another thread only reads, so it can't leave anything half done.
        let mut voxels = self.voxels.write().unwrap_or_else(PoisonError::into_inner);
        let build = voxels.build(&order.choice, order.reach);
        self.textures.update(&voxels, &build.changed, queue);
        Built {
            textures: self.textures.clone(),
            build,
            grid: *voxels.grid(),
            bricks: voxels.bricks(),
            voxels: Arc::clone(&self.voxels),
        }
    }
}

/// Does every job until nobody listens any more.
pub(super) fn build(
    orders: &Receiver<Job>,
    device: &RenderDevice,
    queue: &RenderQueue,
    tell: impl Fn((Option<u32>, News)) -> ControlFlow<()>,
) {
    let mut recording: Option<Arc<Recording>> = None;
    let mut places: Option<Places> = None;
    let mut shape: Option<Shape> = None;
    while let Ok(job) = orders.recv() {
        // Only the newest order counts, because dragging gives many.
        let job = orders.try_iter().last().unwrap_or(job);
        let all = LazyCell::new(|| job.all());
        let is_same = |recording: &Arc<_>| Arc::ptr_eq(recording, &job.recording);
        if !recording.as_ref().is_some_and(is_same) {
            shape = None;
            recording = Some(Arc::clone(&job.recording));
            let area = Area::find(&all, job.map);
            let is_known = |places: &Places| area.as_ref() == Some(&*places.0);
            places = match places.filter(is_known) {
                None => area.map(|area| Places(Arc::new(area))),
                known => known,
            };
            let news = match &places {
                Some(places) => News::Found(places.clone()),
                None => News::Failed(EMPTY.to_owned()),
            };
            if tell((Some(job.opening), news)).is_break() {
                return;
            }
        }
        let is_ordered =
            |shape: &Shape| Some(shape.detail) == job.order.as_ref().map(|it| it.detail);
        shape = shape.filter(is_ordered);
        let (Some(order), Some(Places(area))) = (&job.order, &places) else {
            continue;
        };
        let shape = shape.get_or_insert_with(|| {
            let voxels = Voxels::new(&all, job.map, area, order.detail.voxel());
            Shape::new(voxels, order.detail, device)
        });
        let built = News::Built(Box::new(shape.build(order, queue)));
        if tell((Some(job.opening), built)).is_break() {
            return;
        }
    }
}
