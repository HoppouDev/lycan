//! Builds voxels, one order after the other.

use std::ops::ControlFlow;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, PoisonError, RwLock};

use bevy::prelude::*;
use bevy::render::renderer::{RenderDevice, RenderQueue};
use lycan_recording::{Captures, MapId, Recording};
use lycan_render::{Look, Rays, Textures};
use lycan_volume::{Area, Build, Grid, SCALE, Tree, Voxels};

use super::{News, Order};
use crate::settings::Detail;

/// Says that there is nothing to build voxels from.
const EMPTY: &str =
    "Nobody was here long enough to show anything. Open another recording with Ctrl+O.";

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

    /// Returns the middle of each brick in meters.
    pub(crate) fn places(&self) -> impl Iterator<Item = Vec3> {
        let places = self.tree.places().iter();
        places.map(|place| self.grid.middle(*place))
    }
}

/// Is everything that voxels are built from.
#[derive(Clone, Debug)]
pub(super) struct Job {
    pub(super) recording: Arc<Recording>,
    /// Has the captures of earlier recordings.
    pub(super) older: Arc<Captures>,
    pub(super) map: MapId,
    pub(super) order: Order,
    /// Is the opening that it belongs to.
    pub(super) opening: u32,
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
            false => Arc::new(recording.after(&job.older)),
        };
        let area = Area::find(&all, job.map)?;
        Some(Ground {
            recording,
            all,
            area,
        })
    }
}

/// Has the voxels of one detail, in memory and on the graphics card.
struct Shape {
    detail: Detail,
    textures: Textures,
    voxels: Arc<RwLock<Voxels>>,
}

impl Shape {
    fn new(ground: &Ground, job: &Job, device: &RenderDevice) -> Self {
        let detail = job.order.detail;
        let voxels = Voxels::new(&ground.all, job.map, &ground.area, detail.voxel());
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
            tree: Arc::clone(voxels.tree()),
            voxels: Arc::clone(&self.voxels),
        }
    }
}

/// Builds the voxels of every order until nobody listens any more.
pub(super) fn build(
    orders: &Receiver<Job>,
    device: &RenderDevice,
    queue: &RenderQueue,
    tell: impl Fn((Option<u32>, News)) -> ControlFlow<()>,
) {
    let mut ground: Option<Ground> = None;
    let mut shape: Option<Shape> = None;
    while let Ok(job) = orders.recv() {
        // Only the newest order counts, because dragging gives many.
        let job = orders.try_iter().last().unwrap_or(job);
        let is_same = |ground: &Ground| Arc::ptr_eq(&ground.recording, &job.recording);
        if !ground.as_ref().is_some_and(is_same) {
            ground = Ground::new(&job);
            shape = None;
        }
        shape = shape.filter(|shape| shape.detail == job.order.detail);
        let news = match &ground {
            Some(ground) => {
                let shape = shape.get_or_insert_with(|| Shape::new(ground, &job, device));
                News::Built(Box::new(shape.build(&job.order, queue)))
            }
            None => News::Failed(EMPTY.to_owned()),
        };
        if tell((Some(job.opening), news)).is_break() {
            return;
        }
    }
}
