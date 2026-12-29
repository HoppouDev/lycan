//! Lets a view come to rest, where it averages frames until it is as smooth as it gets.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use bevy::camera::MainPassResolutionOverride;
use bevy::ecs::query::QueryItem;
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::extract_component::ExtractComponent;
use bevy::render::sync_component::SyncComponent;

/// Is how many frames of people are averaged, after which their edges don't get any smoother.
pub const STILL: u32 = 16;
/// Is how high a camera without perspective is above what it looks at in meters.
///
/// Nothing is behind it from there.
pub const HIGH: f32 = 2000.0;
/// Is after how many frames those of a map that moves look at the same places again.
const LOOP: u32 = 256;

/// Is how far a view has come to rest.
#[derive(Clone, Component, Debug, ExtractComponent)]
#[extract_app(RenderApp)]
pub struct Rest {
    /// Counts the frames of people that are averaged, which starts once the voxels are finished.
    pub frame: u32,
    /// Is how many frames of the voxels are averaged, after a first one that shows them at once.
    pub voxel_frames: u32,
    /// Is how many frames the voxels still need, which the last pass tells.
    missing: Arc<AtomicU32>,
    /// Says whether the picture of the voxels and of the map behind them may have to change.
    pub needs_map: bool,
    /// Says whether time goes on for the map, which then looks different in each frame.
    pub is_live: bool,
    /// Says whether characters throw shadows onto the map, which only follow them while it is drawn.
    pub has_shadows: bool,
}

impl Rest {
    /// Starts a view whose voxels average this many frames.
    pub fn new(voxel_frames: u32) -> Self {
        Rest {
            frame: 0,
            voxel_frames,
            missing: Arc::new(AtomicU32::new(voxel_frames)),
            needs_map: true,
            is_live: false,
            has_shadows: true,
        }
    }

    /// Returns the share of all frames that are done, when this many are left.
    pub fn share(&self, left: u32) -> f32 {
        1.0 - left as f32 / (self.voxel_frames + STILL) as f32
    }

    /// Goes on to the next frame, and returns how many are left until the view is finished.
    pub fn go_on(&mut self) -> u32 {
        let missing = self.take_missing();
        self.frame = match missing {
            // Each frame of a map that moves looks at another place.
            0 if self.is_live => self.frame % LOOP + 1,
            0 => (self.frame + 1).min(STILL),
            _ => 0,
        };
        missing + STILL.saturating_sub(self.frame)
    }

    /// Goes back to the first frame because something moved, and returns how many are left.
    pub fn start_over(&mut self) -> u32 {
        self.frame = 0;
        self.take_missing() + STILL
    }

    /// Returns how many frames the voxels still need, which also need the map behind them.
    fn take_missing(&mut self) -> u32 {
        // Without voxels, no pass would ever tell that nothing is missing any more.
        let missing = self.missing.swap(0, Ordering::Relaxed);
        self.needs_map = missing > 0;
        missing
    }

    /// Tells how many frames of the voxels were drawn.
    pub(crate) fn tell(&self, drawn: u32) {
        let missing = (self.voxel_frames + 1).saturating_sub(drawn);
        self.missing.store(missing, Ordering::Relaxed);
    }
}

/// Has half of the size of a camera's image while it draws at half of the resolution.
#[derive(Clone, Component, Copy, Debug, Default, PartialEq)]
pub struct Halved {
    /// Is for this frame.
    pub now: Option<UVec2>,
    /// Is for the next frame, because the camera of the map needs another size at the same time.
    pub next: Option<UVec2>,
}

impl SyncComponent<RenderApp> for Halved {
    type Target = MainPassResolutionOverride;
}

impl ExtractComponent<RenderApp> for Halved {
    type QueryData = &'static Self;
    type QueryFilter = ();
    type Out = MainPassResolutionOverride;

    fn extract_component(halved: QueryItem<'_, '_, Self::QueryData>) -> Option<Self::Out> {
        halved.now.map(MainPassResolutionOverride)
    }
}

/// Returns the offset that makes Bevy look at a place in a pixel for a frame of people.
pub fn shake(frame: u32, clip: Mat4) -> Vec2 {
    let offset = spread(frame);
    if clip.w_axis.w == 0.0 {
        return offset;
    }
    // Without perspective, Bevy scales it by the projection and by how far away something is.
    offset * 2.0 / (vec2(clip.x_axis.x, clip.y_axis.y) * HIGH)
}

/// Returns where in a pixel a frame looks, which fills it evenly over time.
pub(crate) fn spread(frame: u32) -> Vec2 {
    if frame == 0 {
        return Vec2::ZERO;
    }
    // This is the Halton sequence, whose points never clump together.
    let halton = |base: u32| {
        let (mut rest, mut share, mut sum) = (frame, 1.0, 0.0);
        while rest > 0 {
            share /= base as f32;
            sum += share * (rest % base) as f32;
            rest /= base;
        }
        sum
    };
    vec2(halton(2), halton(3)) - 0.5
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Look;

    #[test]
    fn people_are_averaged_once_the_voxels_are_finished_and_nobody_moves() {
        let mut rest = Rest::new(64);
        assert_eq!(rest.go_on(), 64 + STILL);
        rest.tell(64);
        assert_eq!(rest.go_on(), 1 + STILL);
        assert_eq!(rest.frame, 0);
        for left in (0..STILL).rev() {
            assert_eq!(rest.go_on(), left);
        }
        assert_eq!(rest.go_on(), 0);
        assert_eq!(rest.frame, STILL);
        assert_eq!(rest.start_over(), STILL);
        assert_eq!(rest.frame, 0);
    }

    #[test]
    fn frames_go_on_while_the_map_moves() {
        let mut rest = Rest::new(0);
        rest.is_live = true;
        for _ in 0..=STILL {
            rest.go_on();
        }
        assert_eq!(rest.frame, STILL + 1);
        rest.is_live = false;
        assert_eq!(rest.go_on(), 0);
        assert_eq!(rest.frame, STILL);
    }

    #[test]
    fn frames_spread_evenly_in_a_pixel() {
        for count in [STILL, Look::Fog.frames(), Look::Surface.frames()] {
            let places: Vec<Vec2> = (1..=count).map(spread).collect();
            assert!(places.iter().all(|place| place.abs().max_element() <= 0.5));
            let middle = places.iter().sum::<Vec2>() / count as f32;
            // Nobody sees a picture move by a twentieth of a pixel.
            assert!(middle.length() < 0.05, "{middle} after {count}");
        }
        assert_eq!(spread(0), Vec2::ZERO);
    }
}
