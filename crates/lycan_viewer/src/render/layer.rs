//! Keeps the voxels and the map of each view as two pictures without people.
//!
//! That of the voxels only changes when it has to, because their rays take the longest.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use bevy::camera::MainPassResolutionOverride;
use bevy::core_pipeline::core_3d::CORE_3D_DEPTH_FORMAT;
use bevy::image::ToExtents;
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::camera::{ExtractedCamera, TemporalJitter};
use bevy::render::extract_component::ExtractComponent;
use bevy::render::render_resource::{
    BufferId, TextureDescriptor, TextureDimension, TextureFormat, TextureUsages, TextureView,
    TextureViewDescriptor,
};
use bevy::render::renderer::RenderDevice;
use bevy::render::sync_world::MainEntity;
use bevy::render::view::ExtractedView;

use super::{Look, Rays};
use crate::camera::{STILL, shake, spread};
use crate::map::{Backdrop, MapView};
use crate::volume::Textures;

/// Is how many frames of a map that moves are blended, so that its edges are smooth.
const BLENDED: u32 = 16;
/// Is after how many frames those of a map that moves look at the same places again.
const LOOP: u32 = 256;

/// Is how far a view has come to rest.
#[derive(Clone, Component, Debug, ExtractComponent)]
#[extract_app(RenderApp)]
pub(crate) struct Rest {
    /// Counts the frames of people that are averaged, which starts once the voxels are finished.
    pub(crate) frame: u32,
    /// Is how many frames of the voxels are averaged, after a first one that shows them at once.
    pub(crate) voxel_frames: u32,
    /// Is how many frames the voxels still need, which the last pass tells.
    missing: Arc<AtomicU32>,
    /// Says whether the picture of the voxels and of the map behind them may have to change.
    pub(crate) needs_map: bool,
    /// Says whether time goes on for the map, which then looks different in each frame.
    pub(crate) is_live: bool,
}

impl Rest {
    pub(crate) fn new(voxel_frames: u32) -> Self {
        Rest {
            frame: 0,
            voxel_frames,
            missing: Arc::new(AtomicU32::new(voxel_frames)),
            needs_map: true,
            is_live: false,
        }
    }

    /// Returns the share of all frames that are done, when this many are left.
    pub(crate) fn share(&self, left: u32) -> f32 {
        1.0 - left as f32 / (self.voxel_frames + STILL) as f32
    }

    /// Goes on to the next frame, and returns how many are left until the view is finished.
    pub(crate) fn go_on(&mut self, is_moving: bool) -> u32 {
        // Without voxels, no pass would ever tell that nothing is missing any more.
        let missing = self.missing.swap(0, Ordering::Relaxed);
        self.frame = match is_moving || missing > 0 {
            true => 0,
            // Each frame of a map that moves looks at another place.
            false if self.is_live => self.frame % LOOP + 1,
            false => (self.frame + 1).min(STILL),
        };
        self.needs_map = missing > 0;
        missing + STILL.saturating_sub(self.frame)
    }

    /// Tells how many frames of the voxels were drawn.
    pub(super) fn tell(&self, drawn: u32) {
        let missing = (self.voxel_frames + 1).saturating_sub(drawn);
        self.missing.store(missing, Ordering::Relaxed);
    }
}

/// Has the pictures of the voxels and of the map.
#[derive(Component, Debug)]
pub(super) struct Layer {
    size: UVec2,
    /// Has the average of all frames, with how much of each pixel the voxels hide.
    pub(super) color: TextureView,
    /// Is where the surface is.
    pub(super) depth: TextureView,
    /// Have the map with its final colors in the last two frames.
    maps: [TextureView; 2],
    /// Is which of them is the last one.
    last: usize,
    /// Is where the map was when it was last drawn.
    pub(super) map_depth: TextureView,
    /// Marks which pixels of the fog are filled.
    pub(super) filled: TextureView,
    /// Have fog for every second and every fourth pixel in both directions.
    pub(super) coarse: [TextureView; 2],
    /// Marks which of every second pixel are filled.
    pub(super) coarse_depth: TextureView,
    shown: Shown,
    /// Counts the frames of the voxels that were drawn since they had to change.
    pub(super) frames: u32,
    /// Counts all frames of voxels and map since the view changed.
    turn: u32,
}

/// Is everything that the picture of the voxels depends on.
#[derive(Clone, Debug, PartialEq)]
struct Shown {
    seen: Seen,
    rays: Rays,
    look: Look,
    nodes: BufferId,
    build: u32,
}

/// Is everything that the picture of the map depends on, but time.
#[derive(Clone, Debug, PartialEq)]
struct Seen {
    eye: Mat4,
    clip: Mat4,
    /// Is half of the size of the picture while the camera is slow.
    size: UVec2,
    /// Is 0 without a map.
    map: u32,
    sky: Option<AssetId<Image>>,
}

/// Returns the size of a picture with every second pixel, and one more after the last.
pub(super) fn half(size: UVec2) -> UVec2 {
    (size + 1) / 2 + 1
}

impl Layer {
    /// Returns whether the map is shown.
    pub(super) fn has_map(&self) -> bool {
        self.shown.seen.map > 0
    }

    /// Returns the texture of the sky, if it is shown.
    pub(super) fn sky(&self) -> Option<AssetId<Image>> {
        self.shown.seen.sky
    }

    /// Returns the last picture of the map, and the one before, which the next one replaces.
    pub(super) fn maps(&self) -> [&TextureView; 2] {
        [&self.maps[self.last], &self.maps[1 - self.last]]
    }

    /// Goes on after a frame, which has a new picture of the map if there is one.
    pub(super) fn go_on(&mut self) {
        self.turn += 1;
        self.last = 1 - self.last;
    }

    /// Draws everything again.
    pub(super) fn start_over(&mut self) {
        (self.frames, self.turn) = (0, 0);
    }

    /// Returns how many pixels are drawn, which start in the upper left corner.
    pub(super) fn pixels(&self) -> UVec2 {
        self.shown.seen.size
    }

    fn new(device: &RenderDevice, size: UVec2, shown: Shown) -> Self {
        let texture = |label, size: UVec2, format| {
            let texture = device.create_texture(&TextureDescriptor {
                label: Some(label),
                size: size.to_extents(),
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format,
                usage: TextureUsages::TEXTURE_BINDING | TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            texture.create_view(&TextureViewDescriptor::default())
        };
        Layer {
            size,
            color: texture("layer color", size, TextureFormat::Rgba16Float),
            depth: texture("layer depth", size, CORE_3D_DEPTH_FORMAT),
            maps: ["map"; 2].map(|name| texture(name, size, TextureFormat::Rgba16Float)),
            map_depth: texture("map depth", size, CORE_3D_DEPTH_FORMAT),
            filled: texture("layer filled", size, CORE_3D_DEPTH_FORMAT),
            coarse: [half(size), half(half(size))]
                .map(|size| texture("coarse fog", size, TextureFormat::Rgba16Float)),
            coarse_depth: texture("coarse depth", half(size), CORE_3D_DEPTH_FORMAT),
            shown,
            last: 0,
            frames: 0,
            turn: 0,
        }
    }
}

/// Finds out which frame of its voxels each view needs.
pub(super) fn prepare(
    mut commands: Commands,
    device: Res<RenderDevice>,
    textures: Option<Res<Textures>>,
    mut views: Query<(
        Entity,
        &ExtractedCamera,
        &ExtractedView,
        Option<&MainPassResolutionOverride>,
        &Look,
        &mut Rays,
        &Rest,
        Option<&mut Layer>,
        Option<&Backdrop>,
    )>,
    mut maps: Query<(&MainEntity, &mut TemporalJitter), With<MapView>>,
) {
    let Some(textures) = textures else { return };
    for (entity, camera, view, halved, look, mut rays, rest, layer, backdrop) in &mut views {
        let Some(size) = camera.physical_target_size else {
            continue;
        };
        let shown = Shown {
            seen: Seen {
                eye: view.world_from_view.to_matrix(),
                clip: view.clip_from_view,
                size: halved.map_or(size, |halved| halved.0),
                map: backdrop.map_or(0, |backdrop| backdrop.version),
                sky: backdrop.and_then(|backdrop| backdrop.sky),
            },
            rays: *rays,
            look: *look,
            nodes: textures.nodes.id(),
            build: textures.build,
        };
        let (mut turn, mut place) = (0, 0);
        match layer {
            Some(mut layer) if layer.size == size => {
                if layer.shown.seen != shown.seen {
                    layer.start_over();
                }
                if layer.shown != shown {
                    (layer.shown, layer.frames) = (shown, 0);
                }
                (rays.frame, turn) = (layer.frames, layer.turn);
                // The same voxels look the same again, whatever the map did meanwhile.
                place = match layer.frames <= rest.voxel_frames {
                    true => layer.frames,
                    false => layer.turn,
                };
            }
            _ => drop(
                commands
                    .entity(entity)
                    .insert(Layer::new(&device, size, shown)),
            ),
        }
        rays.aside = spread(place);
        // The first frame only shows the map at once, so the second one replaces it.
        // While something moves, old frames must not count for too long.
        let most = if rest.is_live { BLENDED } else { u32::MAX };
        rays.share = 1.0 / turn.clamp(1, most) as f32;
        for (entity, mut jitter) in &mut maps {
            // Both parts of the picture look at the same place in each pixel.
            if backdrop.is_some_and(|backdrop| backdrop.camera == entity.id()) {
                jitter.offset = shake(place, view.clip_from_view);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn people_are_averaged_once_the_voxels_are_finished_and_nobody_moves() {
        let mut rest = Rest::new(64);
        assert_eq!(rest.go_on(false), 64 + STILL);
        rest.tell(64);
        assert_eq!(rest.go_on(false), 1 + STILL);
        assert_eq!(rest.frame, 0);
        for left in (0..STILL).rev() {
            assert_eq!(rest.go_on(false), left);
        }
        assert_eq!(rest.go_on(false), 0);
        assert_eq!(rest.frame, STILL);
        assert_eq!(rest.go_on(true), STILL);
        assert_eq!(rest.frame, 0);
    }

    #[test]
    fn frames_go_on_while_the_map_moves() {
        let mut rest = Rest::new(0);
        rest.is_live = true;
        for _ in 0..=STILL {
            rest.go_on(false);
        }
        assert_eq!(rest.frame, STILL + 1);
        rest.is_live = false;
        assert_eq!(rest.go_on(false), 0);
        assert_eq!(rest.frame, STILL);
    }
}
