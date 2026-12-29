//! Shows voxels as a surface, as fog or as flat columns, together with the map and the people.

mod pipelines;
mod rays;
pub(crate) mod textures;

use bevy::core_pipeline::prepass::ViewPrepassTextures;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::render::camera::ExtractedCamera;
use bevy::render::extract_component::{ComponentUniforms, DynamicUniformIndex};
use bevy::render::render_resource::{
    BindGroup, BindGroupEntries, PipelineCache, StoreOp, TextureView,
};
use bevy::render::renderer::{RenderContext, RenderDevice, ViewQuery};
use bevy::render::sync_world::MainEntity;
use bevy::render::view::{ViewDepthStencilTexture, ViewTarget, ViewUniformOffset, ViewUniforms};

use self::pipelines::{Pass, Pipelines};
use self::textures::Textures;
use crate::layer::{Layer, half};
use crate::map::camera::{Backdrop, MapView};
use crate::rest::Rest;
use crate::stroke::{Stroke, cleared, emptied, kept, paint};

pub(crate) use self::pipelines::prepare;
pub use self::rays::{Look, Rays};

/// Has everything that the passes of all views read.
#[derive(SystemParam)]
pub(crate) struct Sources<'w, 's> {
    /// Has the cameras of maps and characters, which are only extracted when they draw.
    cameras: Query<
        'w,
        's,
        (
            &'static MainEntity,
            &'static ViewTarget,
            &'static ViewPrepassTextures,
        ),
        (With<MapView>, With<ExtractedCamera>),
    >,
    textures: Option<Res<'w, Textures>>,
    cache: Res<'w, PipelineCache>,
    views: Res<'w, ViewUniforms>,
    rays: Res<'w, ComponentUniforms<Rays>>,
}

impl Sources<'_, '_> {
    /// Returns the picture of the map or of the characters in this frame and its depth, if this camera drew.
    fn drawn_by(&self, camera: Entity) -> Option<[&TextureView; 2]> {
        let mut cameras = self.cameras.iter();
        let (_, target, depth) = cameras.find(|(own, ..)| own.id() == camera)?;
        // It has no water, so that whoever is in the water can be seen.
        Some([target.main_texture_view(), depth.depth_only_view()?])
    }

    /// Binds what all passes of a view need, or nothing while some of it is missing.
    fn bind(
        &self,
        device: &RenderDevice,
        pass: &Pass,
        figures: &TextureView,
        map: Option<[&TextureView; 2]>,
    ) -> Option<BindGroup> {
        let textures = self.textures.as_ref()?;
        let [map, map_depth] = map.unwrap_or(pass.no_map.each_ref());
        Some(device.create_bind_group(
            "voxels",
            &self.cache.get_bind_group_layout(&pass.layout),
            &BindGroupEntries::sequential((
                self.views.uniforms.binding()?,
                self.rays.uniforms().binding()?,
                textures.nodes.as_entire_binding(),
                &textures.levels,
                &textures.corners,
                &pass.sampler,
                figures,
                &pass.viridis,
                map,
                map_depth,
            )),
        ))
    }
}

/// Is a view while its passes are drawn.
struct Canvas<'a> {
    /// Has what all passes need, and where the view is in it.
    group: (&'a BindGroup, &'a [u32]),
    layer: &'a Layer,
    pass: &'a Pass,
    pipelines: &'a Pipelines<'a>,
    cache: &'a PipelineCache,
}

impl Canvas<'_> {
    /// Adds this frame of the map to its picture.
    fn draw_map(&self, context: &mut RenderContext) {
        let [last, next] = self.layer.maps();
        let last = self
            .pass
            .bind_before(context.render_device(), self.cache, last);
        let stroke = Stroke {
            name: "map",
            pipelines: &[self.pipelines.blend_map],
            before: Some(&last),
            onto: emptied(next),
            depth: Some(cleared(&self.layer.map_depth, 0.0)),
            size: self.layer.pixels(),
            share: 1.0,
        };
        paint(context, self.group, stroke);
    }

    /// Adds a frame to the picture of the voxels.
    fn draw_voxels(&self, context: &mut RenderContext, look: Look) {
        let layer = self.layer;
        let stroke = Stroke {
            name: "layer",
            pipelines: &[self.pipelines.alone],
            before: None,
            onto: match layer.frames {
                0 => emptied(&layer.color),
                _ => kept(&layer.color),
            },
            depth: (look == Look::Surface).then(|| cleared(&layer.depth, 0.0)),
            size: layer.pixels(),
            // The first frame only shows the voxels at once, so the second one replaces it.
            share: 1.0 / layer.frames.max(1) as f32,
        };
        match look {
            Look::Fog => self.draw_fog(context, stroke),
            Look::Surface | Look::Flat => paint(context, self.group, stroke),
        }
    }

    /// Draws the fog for more and more pixels, where `last` is the pass for all of them.
    fn draw_fog(&self, context: &mut RenderContext, last: Stroke) {
        let layer = self.layer;
        let device = context.render_device();
        let coarse = layer.coarse.each_ref();
        let [of_2, of_4] = coarse.map(|fog| self.pass.bind_before(device, self.cache, fog));
        let size = half(layer.pixels());
        let first = Stroke {
            name: "coarse",
            pipelines: &[self.pipelines.alone],
            before: None,
            onto: emptied(&layer.coarse[1]),
            depth: None,
            size: half(size),
            share: 1.0,
        };
        paint(context, self.group, first);
        let second = Stroke {
            name: "coarse",
            pipelines: &self.pipelines.fog_of_2,
            before: Some(&of_4),
            onto: emptied(&layer.coarse[0]),
            depth: Some(cleared(&layer.coarse_depth, 1.0)),
            size,
            share: 1.0,
        };
        paint(context, self.group, second);
        let third = Stroke {
            pipelines: &self.pipelines.fog,
            before: Some(&of_2),
            depth: Some(cleared(&layer.filled, 1.0)),
            ..last
        };
        paint(context, self.group, third);
    }
}

/// Draws the voxels for a camera, and sends rays only when they would find something new.
pub(crate) fn draw(
    view: ViewQuery<(
        &ViewTarget,
        &ViewDepthStencilTexture,
        &ViewPrepassTextures,
        &ViewUniformOffset,
        &DynamicUniformIndex<Rays>,
        &Look,
        &Rest,
        &mut Layer,
        Option<&Backdrop>,
    )>,
    pass: Option<Res<Pass>>,
    sources: Sources,
    mut context: RenderContext,
) {
    let (target, depth, prepass, view, index, look, rest, mut layer, backdrop) = view.into_inner();
    let (Some(pass), Some(_)) = (pass, &sources.textures) else {
        return;
    };
    let cache = sources.cache.as_ref();
    let Some(pipelines) = pass.find(cache, *look) else {
        rest.tell(0);
        return;
    };
    let map = backdrop.filter(|_| layer.has_map());
    let map = map.and_then(|backdrop| sources.drawn_by(backdrop.camera));
    let cast = backdrop.and_then(|backdrop| sources.drawn_by(backdrop.cast));
    let device = context.render_device();
    // The voxels end where characters are, and without any of them where the other figures are.
    let group = cast
        .map(|[_, figures]| figures)
        .or_else(|| prepass.depth_only_view())
        .and_then(|figures| sources.bind(device, &pass, figures, map));
    let Some(group) = group else {
        return;
    };
    let group = (&group, &[view.offset, index.index()][..]);
    let canvas = Canvas {
        group,
        layer: &layer,
        pass: &pass,
        pipelines: &pipelines,
        cache,
    };

    if map.is_some() {
        canvas.draw_map(&mut context);
    }
    // Without the picture of the map, this frame would have to be drawn again.
    if map.is_some() || !layer.has_map() {
        if layer.frames <= rest.voxel_frames {
            canvas.draw_voxels(&mut context, *look);
            layer.frames += 1;
        }
        layer.go_on();
    }
    // Parts of the map or of characters are missing until all of their shaders are ready.
    let is_waiting = cache.waiting_pipelines().next().is_some();
    if map.is_some() && is_waiting {
        layer.start_over();
    }
    rest.tell(match cast.is_some() && is_waiting {
        true => 0,
        false => layer.frames,
    });

    if let Some([characters, _]) = cast {
        let characters = pass.bind_before(context.render_device(), cache, characters);
        let stroke = Stroke {
            name: "characters",
            pipelines: &[pipelines.show_cast],
            before: Some(&characters),
            onto: target.get_color_attachment(),
            depth: Some(depth.get_attachment(StoreOp::Store)),
            size: layer.pixels(),
            share: 1.0,
        };
        paint(&mut context, group, stroke);
    }
    let finished = pass.finish(context.render_device(), cache, &layer);
    let stroke = Stroke {
        name: "voxels",
        pipelines: &[pipelines.show],
        before: Some(&finished),
        onto: target.get_color_attachment(),
        depth: (*look != Look::Flat).then(|| depth.get_attachment(StoreOp::Store)),
        size: layer.pixels(),
        share: 1.0,
    };
    paint(&mut context, group, stroke);
}
