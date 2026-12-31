//! Lets a view rest once everything in it is drawn.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use bevy::camera::MainPassResolutionOverride;
use bevy::ecs::query::QueryItem;
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::extract_component::ExtractComponent;
use bevy::render::sync_component::SyncComponent;

/// Is how high a camera without perspective is above what it looks at in meters.
///
/// Nothing is behind it from there.
pub const HIGH: f32 = 2000.0;

/// Says what a view still has to draw.
#[derive(Clone, Component, Debug, ExtractComponent)]
#[extract_app(RenderApp)]
pub struct Rest {
    /// Says whether the last frame lacks something, which the last pass tells.
    is_missing: Arc<AtomicBool>,
    /// Says whether the picture of the voxels and of the map behind them may have to change.
    pub needs_map: bool,
    /// Says whether time goes on for the map, which then looks different in each frame.
    pub is_live: bool,
}

impl Default for Rest {
    fn default() -> Self {
        Rest {
            is_missing: Arc::new(AtomicBool::new(true)),
            needs_map: true,
            is_live: false,
        }
    }
}

impl Rest {
    /// Goes on to the next frame, and returns whether the last one still lacks something.
    ///
    /// Voxels also need the map behind them.
    pub fn go_on(&mut self) -> bool {
        // Without voxels, no pass would ever tell that nothing is missing any more.
        self.needs_map = self.is_missing.swap(false, Ordering::Relaxed);
        self.needs_map
    }

    /// Tells whether voxels or shaders are missing in this frame.
    pub(crate) fn tell(&self, is_missing: bool) {
        self.is_missing.store(is_missing, Ordering::Relaxed);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_view_rests_once_nothing_is_missing() {
        let mut rest = Rest::default();
        assert!(rest.go_on() && rest.needs_map);
        rest.tell(true);
        assert!(rest.go_on() && rest.needs_map);
        rest.tell(false);
        assert!(!rest.go_on() && !rest.needs_map);
    }
}
