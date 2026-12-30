//! Keeps the voxels and the map of each view as two pictures without people.
//!
//! That of the voxels only changes when it has to, because their rays take the longest.

use bevy::camera::MainPassResolutionOverride;
use bevy::core_pipeline::core_3d::CORE_3D_DEPTH_FORMAT;
use bevy::image::ToExtents;
use bevy::prelude::*;
use bevy::render::camera::{ExtractedCamera, TemporalJitter};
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
use crate::rest::{Rest, shake, spread};

/// Is how many frames of a map that moves are blended, so that its edges are smooth.
const BLENDED: u32 = 16;

/// Has the pictures of the voxels and of the map.
#[derive(Component, Debug)]
pub(super) struct Layer {
    size: UVec2,
    /// Has the average of all frames, with how much of each pixel the voxels hide.
    pub(super) color: TextureView,
    /// Is where the surface is, or where the map was when the fog in front of it was drawn first.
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
    /// Keeps where the map is now, so that all frames of the fog end at the same places.
    pub(super) fn keep_map(&self, context: &mut RenderContext) {
        context.command_encoder().copy_texture_to_texture(
            self.map_depth.texture().as_image_copy(),
            self.depth.texture().as_image_copy(),
            self.size.to_extents(),
        );
    }

    /// Returns whether the map is shown.
    pub(super) fn has_map(&self) -> bool {
        self.shown.seen.map > 0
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

    /// Starts over with the voxels, or with everything, as far as something else is shown now.
    fn show(&mut self, shown: Shown) {
        if self.shown.seen != shown.seen {
            self.start_over();
        }
        if self.shown != shown {
            (self.shown, self.frames) = (shown, 0);
        }
    }

    /// Returns which of the places in a pixel the next frame looks at.
    fn place(&self, rest: &Rest) -> u32 {
        // The same voxels look the same again, whatever the map did meanwhile.
        match self.frames <= rest.voxel_frames {
            true => self.frames,
            false => self.turn,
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
    mut maps: Query<(&MainEntity, &mut TemporalJitter, Option<&Haze>), With<MapView>>,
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
        if let Some(mut layer) = layer
            && layer.size == size
        {
            layer.show(shown);
            (rays.frame, turn) = (layer.frames, layer.turn);
            place = layer.place(rest);
        } else {
            let layer = Layer::new(&device, size, shown);
            commands.entity(entity).insert(layer);
        }
        rays.aside = spread(place);
        // The second frame replaces the first, and old ones must not count for long in a map that moves.
        let most = if rest.is_live { BLENDED } else { u32::MAX };
        rays.share = 1.0 / turn.clamp(1, most) as f32;
        for (entity, mut jitter, haze) in &mut maps {
            // Both parts of the picture look at the same place in each pixel.
            if backdrop.is_some_and(|backdrop| backdrop.camera == entity.id()) {
                jitter.offset = shake(place, view.clip_from_view);
                // Voxels don't depend on it, so it must not be in what is shown.
                rays.haze = haze.map_or(Vec3::ZERO, Haze::range);
            }
        }
    }
}
