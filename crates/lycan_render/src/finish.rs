//! Begins and ends the picture of each camera, which spares the copies that Bevy would make.
//!
//! No camera here shows its own texture, so Bevy neither clears nor copies any of them.

use bevy::anti_alias::smaa::Smaa;
use bevy::camera::{MainPassResolutionOverride, NormalizedRenderTarget};
use bevy::core_pipeline::core_3d::{AlphaMask3d, Opaque3d, Transparent3d};
use bevy::prelude::*;
use bevy::render::camera::ExtractedCamera;
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_phase::{ViewBinnedRenderPhases, ViewSortedRenderPhases};
use bevy::render::render_resource::{LoadOp, RenderPassDescriptor, TextureView};
use bevy::render::renderer::{RenderContext, ViewQuery};
use bevy::render::texture::GpuImage;
use bevy::render::view::{ExtractedView, ViewTarget};

use crate::colors;
use crate::layer::Layer;
use crate::map::camera::MapView;
use crate::rest::Rest;
use crate::stroke::emptied;
use crate::voxels::Rays;

/// Returns the picture that the user sees of a camera.
pub(crate) fn shown<'a>(
    target: &'a ViewTarget,
    camera: &ExtractedCamera,
    images: &'a RenderAssets<GpuImage>,
) -> Option<&'a TextureView> {
    // Bevy only has another one here while it takes a screenshot.
    if let Some(other) = target.out_texture() {
        return Some(other);
    }
    let Some(NormalizedRenderTarget::Image(image)) = &camera.target else {
        return None;
    };
    Some(&images.get(&image.handle)?.texture_view)
}

/// Finds views of which the map is everything that they show, so that a single pass can draw them.
pub(crate) fn choose(
    mut views: Query<(
        &ExtractedView,
        &Rays,
        &Rest,
        &mut Layer,
        Has<Smaa>,
        Has<MainPassResolutionOverride>,
    )>,
    solid: Res<ViewBinnedRenderPhases<Opaque3d>>,
    cut: Res<ViewBinnedRenderPhases<AlphaMask3d>>,
    clear: Res<ViewSortedRenderPhases<Transparent3d>>,
) {
    for (view, rays, rest, mut layer, is_smooth, is_halved) in &mut views {
        let view = &view.retained_view_entity;
        let has_others = solid.get(view).is_some_and(|phase| !phase.is_empty())
            || cut.get(view).is_some_and(|phase| !phase.is_empty())
            || clear.get(view).is_some_and(|phase| !phase.items.is_empty());
        let has_voxels = rays.blocks != UVec3::ZERO;
        // Only a map that goes on is drawn in each frame.
        let has_map = layer.has_map() && rest.is_live;
        layer.is_alone = has_map && !has_others && !has_voxels && !is_smooth && !is_halved;
    }
}

/// Empties the texture of a camera, unless nothing uses it.
pub(crate) fn begin(
    view: ViewQuery<(&ViewTarget, Has<MapView>, Option<&Layer>)>,
    mut context: RenderContext,
) {
    let (target, is_map, layer) = view.into_inner();
    if layer.is_some_and(|layer| layer.is_alone) {
        return;
    }
    let mut onto = emptied(target.main_texture_view());
    if !is_map {
        onto.ops.load = LoadOp::Clear(colors::color(colors::NIGHT).to_linear().into());
    }
    drop(context.begin_tracked_render_pass(RenderPassDescriptor {
        label: Some("begin"),
        color_attachments: &[Some(onto)],
        ..default()
    }));
}
