//! Keeps the voxels and the map of each view as two pictures without people.
//!
//! That of the voxels only changes when it has to, because their rays take the longest.

use bevy::camera::MainPassResolutionOverride;
use bevy::core_pipeline::core_3d::CORE_3D_DEPTH_FORMAT;
use bevy::image::ToExtents;
use bevy::prelude::*;
use bevy::render::camera::ExtractedCamera;
use bevy::render::render_resource::{
    BufferId, TextureDescriptor, TextureDimension, TextureFormat, TextureUsages, TextureView,
    TextureViewDescriptor,
};
use bevy::render::renderer::{RenderContext, RenderDevice};
use bevy::render::sync_world::MainEntity;
use bevy::render::view::ExtractedView;

use super::{Look, Rays};
use crate::Textures;
use crate::map::camera::{Backdrop, MapView};
use crate::map::haze::Haze;

/// Has the pictures of the voxels and of the map.
#[derive(Component, Debug)]
pub(super) struct Layer {
    size: UVec2,
    /// Has the voxels, with how much of each pixel they hide.
    pub(super) color: TextureView,
    /// Is where the surface is, or where the map was when the fog in front of it was drawn.
    pub(super) depth: TextureView,
    /// Has the map with its final colors.
    pub(super) map: TextureView,
    /// Is where the map was when it was last drawn.
    pub(super) map_depth: TextureView,
    /// Marks which pixels of the fog are filled.
    pub(super) filled: TextureView,
    /// Have fog for every second and every fourth pixel in both directions.
    pub(super) coarse: [TextureView; 2],
    /// Marks which of every second pixel are filled.
    pub(super) coarse_depth: TextureView,
    shown: Shown,
    /// Says whether the view shows nothing but the map in this frame.
    pub(super) is_alone: bool,
    /// Says whether the picture of the voxels has nothing in it.
    pub(super) is_empty: bool,
    /// Says whether the voxels were drawn since they had to change.
    pub(super) is_drawn: bool,
}

/// Is everything that the picture of the voxels depends on.
#[derive(Clone, Debug, PartialEq)]
struct Shown {
    eye: Mat4,
    clip: Mat4,
    /// Is half of the size of the picture while the camera is slow.
    size: UVec2,
    /// Is 0 without a map.
    map: u32,
    sky: Option<AssetId<Image>>,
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
    /// Keeps where the map is now, so that everyone knows where the fog ends.
    pub(super) fn keep_map(&self, context: &mut RenderContext) {
        context.command_encoder().copy_texture_to_texture(
            self.map_depth.texture().as_image_copy(),
            self.depth.texture().as_image_copy(),
            self.size.to_extents(),
        );
    }

    /// Returns whether the map is shown.
    pub(super) fn has_map(&self) -> bool {
        self.shown.map > 0
    }

    /// Returns whether there are any voxels, which the user can hide.
    pub(super) fn has_voxels(&self) -> bool {
        self.shown.rays.blocks != UVec3::ZERO
    }

    /// Returns how many pixels are drawn, which start in the upper left corner.
    pub(super) fn pixels(&self) -> UVec2 {
        self.shown.size
    }

    /// Has the voxels drawn again if something else is shown now.
    fn show(&mut self, shown: Shown) {
        if self.shown != shown {
            (self.shown, self.is_drawn) = (shown, false);
        }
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
                usage: TextureUsages::TEXTURE_BINDING
                    | TextureUsages::RENDER_ATTACHMENT
                    | TextureUsages::COPY_SRC
                    | TextureUsages::COPY_DST,
                view_formats: &[],
            });
            texture.create_view(&TextureViewDescriptor::default())
        };
        Layer {
            size,
            color: texture("layer color", size, TextureFormat::Rgba16Float),
            depth: texture("layer depth", size, CORE_3D_DEPTH_FORMAT),
            map: texture("map", size, TextureFormat::Rgba16Float),
            map_depth: texture("map depth", size, CORE_3D_DEPTH_FORMAT),
            filled: texture("layer filled", size, CORE_3D_DEPTH_FORMAT),
            coarse: [half(size), half(half(size))]
                .map(|size| texture("coarse fog", size, TextureFormat::Rgba16Float)),
            coarse_depth: texture("coarse depth", half(size), CORE_3D_DEPTH_FORMAT),
            shown,
            is_alone: false,
            is_empty: false,
            is_drawn: false,
        }
    }
}

/// Finds out whether each view needs its voxels again.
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
        Option<&Backdrop>,
    )>,
    maps: Query<(&MainEntity, Option<&Haze>), With<MapView>>,
) {
    let Some(textures) = textures else { return };
    for (entity, camera, view, halved, look, mut rays, layer, backdrop) in &mut views {
        let Some(size) = camera.physical_target_size else {
            continue;
        };
        let shown = Shown {
            eye: view.world_from_view.to_matrix(),
            clip: view.clip_from_view,
            size: halved.map_or(size, |halved| halved.0),
            map: backdrop.map_or(0, |backdrop| backdrop.version),
            sky: backdrop.and_then(|backdrop| backdrop.sky),
            rays: *rays,
            look: *look,
            nodes: textures.nodes.id(),
            build: textures.build,
        };
        if let Some(mut layer) = layer
            && layer.size == size
        {
            layer.show(shown);
        } else {
            let layer = Layer::new(&device, size, shown);
            commands.entity(entity).insert(layer);
        }
        for (entity, haze) in &maps {
            if backdrop.is_some_and(|backdrop| backdrop.camera == entity.id()) {
                // Voxels don't depend on it, so it must not be in what is shown.
                rays.haze = haze.map_or(Vec3::ZERO, Haze::range);
            }
        }
    }
}
