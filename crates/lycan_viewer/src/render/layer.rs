//! Keeps the voxels of each view as a picture without people, which only changes when it has to.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use bevy::camera::MainPassResolutionOverride;
use bevy::core_pipeline::core_3d::CORE_3D_DEPTH_FORMAT;
use bevy::image::ToExtents;
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::camera::ExtractedCamera;
use bevy::render::extract_component::ExtractComponent;
use bevy::render::render_resource::{
    BufferId, TextureDescriptor, TextureDimension, TextureFormat, TextureUsages, TextureView,
    TextureViewDescriptor,
};
use bevy::render::renderer::RenderDevice;
use bevy::render::view::ExtractedView;

use super::{Look, Rays};
use crate::camera::{STILL, spread};
use crate::volume::Textures;

/// Is how many frames of the voxels are averaged, after which light doesn't get any smoother.
pub(crate) const FRAMES: u32 = 256;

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
}

impl Rest {
    pub(crate) fn new(voxel_frames: u32) -> Self {
        Rest {
            frame: 0,
            voxel_frames,
            missing: Arc::new(AtomicU32::new(voxel_frames)),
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
            false => (self.frame + 1).min(STILL),
        };
        missing + STILL - self.frame
    }

    /// Tells how many frames of the voxels were drawn.
    pub(super) fn tell(&self, drawn: u32) {
        let missing = (self.voxel_frames + 1).saturating_sub(drawn);
        self.missing.store(missing, Ordering::Relaxed);
    }
}

/// Is the picture of the voxels alone.
#[derive(Component, Debug)]
pub(super) struct Layer {
    size: UVec2,
    /// Has the average of all frames, with how much of each pixel the voxels hide.
    pub(super) color: TextureView,
    /// Is where the surface is, or marks which pixels of the fog are filled.
    pub(super) depth: TextureView,
    /// Have fog for every second and every fourth pixel in both directions.
    pub(super) coarse: [TextureView; 2],
    /// Marks which of every second pixel are filled.
    pub(super) coarse_depth: TextureView,
    shown: Shown,
    /// Counts the frames that were drawn since the picture had to change.
    pub(super) frames: u32,
}

/// Is everything that the picture of the voxels depends on.
#[derive(Clone, Debug, PartialEq)]
struct Shown {
    eye: Mat4,
    clip: Mat4,
    /// Is half of the size of the picture while the camera is slow.
    size: UVec2,
    rays: Rays,
    look: Look,
    nodes: BufferId,
    build: u32,
}

/// Returns the size of a picture with every second pixel, and one more after the last.
pub(super) fn half(size: UVec2) -> UVec2 {
    (size + 1) / 2 + 1
}

impl Layer {
    /// Returns how many pixels are drawn, which start in the upper left corner.
    pub(super) fn pixels(&self) -> UVec2 {
        self.shown.size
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
            coarse: [half(size), half(half(size))]
                .map(|size| texture("coarse fog", size, TextureFormat::Rgba16Float)),
            coarse_depth: texture("coarse depth", half(size), CORE_3D_DEPTH_FORMAT),
            shown,
            frames: 0,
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
        Option<&mut Layer>,
    )>,
) {
    let Some(textures) = textures else { return };
    for (entity, camera, view, halved, look, mut rays, layer) in &mut views {
        let Some(size) = camera.physical_target_size else {
            continue;
        };
        let shown = Shown {
            eye: view.world_from_view.to_matrix(),
            clip: view.clip_from_view,
            size: halved.map_or(size, |halved| halved.0),
            rays: *rays,
            look: *look,
            nodes: textures.nodes.id(),
            build: textures.build,
        };
        match layer {
            Some(layer) if layer.shown == shown => {
                rays.frame = layer.frames;
                rays.aside = spread(layer.frames);
            }
            Some(mut layer) if layer.size == size => {
                (layer.shown, layer.frames) = (shown, 0);
            }
            _ => drop(
                commands
                    .entity(entity)
                    .insert(Layer::new(&device, size, shown)),
            ),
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
}
