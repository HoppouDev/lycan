//! Shows voxels as a surface, as fog or as flat columns, together with the map and the people.

mod pipelines;
mod rays;
pub(crate) mod textures;

use bevy::camera::MainPassResolutionOverride;
use bevy::core_pipeline::prepass::ViewPrepassTextures;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::render::camera::ExtractedCamera;
use bevy::render::extract_component::{ComponentUniforms, DynamicUniformIndex};
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::{
    BindGroup, BindGroupEntries, LoadOp, PipelineCache, RenderPassDescriptor, RenderPipeline,
    StoreOp, TextureView,
};
use bevy::render::renderer::{RenderContext, RenderDevice, ViewQuery};
use bevy::render::sync_world::MainEntity;
use bevy::render::texture::GpuImage;
use bevy::render::view::{ViewDepthStencilTexture, ViewTarget, ViewUniformOffset, ViewUniforms};

use self::pipelines::{Pass, Pipelines};
use self::textures::Textures;
use crate::colors;
use crate::finish::shown;
use crate::layer::{Layer, half};
use crate::map::camera::{Backdrop, MapView};
use crate::rest::Rest;
use crate::stroke::{Stroke, cleared, emptied, paint};

pub(crate) use self::pipelines::prepare;
pub use self::rays::{Look, Rays};

/// Has everything that the passes of all views read.
#[derive(SystemParam)]
pub(crate) struct Sources<'w, 's> {
    /// Has the cameras of maps, which are only extracted when they draw.
    maps: Query<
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
    /// Returns the picture of the map in this frame and its depth, if the map was drawn.
    fn map_of(&self, backdrop: &Backdrop) -> Option<[&TextureView; 2]> {
        let mut maps = self.maps.iter();
        let (_, target, depth) = maps.find(|(map, ..)| map.id() == backdrop.camera)?;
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
    /// Replaces the picture of the map with this frame.
    fn draw_map(&self, context: &mut RenderContext) {
        let stroke = Stroke {
            name: "map",
            pipelines: &[self.pipelines.draw_map],
            before: None,
            onto: emptied(&self.layer.map),
            depth: Some(cleared(&self.layer.map_depth, 0.0)),
            size: self.layer.pixels(),
        };
        paint(context, self.group, stroke);
    }

    /// Shows the map in this frame and nothing else.
    fn show_map(&self, context: &mut RenderContext, onto: &TextureView, pipeline: &RenderPipeline) {
        let mut onto = emptied(onto);
        onto.ops.load = LoadOp::Clear(colors::color(colors::NIGHT).to_linear().into());
        let stroke = Stroke {
            name: "show map",
            pipelines: &[pipeline],
            before: None,
            onto,
            depth: None,
            size: self.layer.pixels(),
        };
        paint(context, self.group, stroke);
    }

    /// Draws the picture of the voxels.
    fn draw_voxels(&self, context: &mut RenderContext, look: Look) {
        let layer = self.layer;
        let stroke = Stroke {
            name: "layer",
            pipelines: &[self.pipelines.alone],
            before: None,
            onto: emptied(&layer.color),
            depth: (look == Look::Surface).then(|| cleared(&layer.depth, 0.0)),
            size: layer.pixels(),
        };
        match look {
            Look::Fog => self.draw_fog(context, stroke),
            Look::Surface | Look::Flat => paint(context, self.group, stroke),
        }
    }

    /// Empties the picture of the voxels, which spares looking for them.
    fn draw_nothing(&self, context: &mut RenderContext) {
        drop(context.begin_tracked_render_pass(RenderPassDescriptor {
            label: Some("no voxels"),
            color_attachments: &[Some(emptied(&self.layer.color))],
            depth_stencil_attachment: Some(cleared(&self.layer.depth, 0.0)),
            ..default()
        }));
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
        };
        paint(context, self.group, first);
        let second = Stroke {
            name: "coarse",
            pipelines: &self.pipelines.fog_of_2,
            before: Some(&of_4),
            onto: emptied(&layer.coarse[0]),
            depth: Some(cleared(&layer.coarse_depth, 1.0)),
            size,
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
        (
            Option<&Backdrop>,
            &ExtractedCamera,
            Has<MainPassResolutionOverride>,
        ),
    )>,
    pass: Option<Res<Pass>>,
    images: Res<RenderAssets<GpuImage>>,
    sources: Sources,
    mut context: RenderContext,
) {
    let (target, depth, prepass, view, index, look, rest, mut layer, (backdrop, camera, is_small)) =
        view.into_inner();
    let (Some(pass), Some(_)) = (pass, &sources.textures) else {
        return;
    };
    let cache = sources.cache.as_ref();
    // A surface takes the least work when there is none.
    let look = match layer.has_voxels() {
        true => *look,
        false => Look::Surface,
    };
    let Some(pipelines) = pass.find(cache, look) else {
        rest.tell(true);
        return;
    };
    let map = backdrop.filter(|_| layer.has_map());
    let map = map.and_then(|backdrop| sources.map_of(backdrop));
    let device = context.render_device();
    let group = prepass
        .depth_only_view()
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

    if layer.is_alone && is_small && map.is_some() {
        // The last pass enlarges this picture.
        canvas.draw_map(&mut context);
        rest.tell(cache.waiting_pipelines().next().is_some());
        return;
    }
    if layer.is_alone {
        let onto = map.and_then(|_| shown(target, camera, &images));
        let pipeline = cache.get_render_pipeline(pass.show_map);
        if let (Some(onto), Some(pipeline)) = (onto, pipeline) {
            canvas.show_map(&mut context, onto, pipeline);
        }
        let is_waiting = cache.waiting_pipelines().next().is_some();
        rest.tell(is_waiting || onto.is_none() || pipeline.is_none());
        return;
    }
    if map.is_some() {
        canvas.draw_map(&mut context);
    }
    // Without the picture of the map, this frame would have to be drawn again.
    if !layer.is_drawn && (map.is_some() || !layer.has_map()) {
        if layer.has_voxels() {
            if map.is_some() {
                layer.keep_map(&mut context);
            }
            canvas.draw_voxels(&mut context, look);
        } else if !layer.is_empty {
            canvas.draw_nothing(&mut context);
        }
        layer.is_empty = !layer.has_voxels();
        layer.is_drawn = true;
    }
    // Parts of the map and figures are missing until all of their shaders are ready.
    let is_waiting = cache.waiting_pipelines().next().is_some();
    if map.is_some() && is_waiting {
        layer.is_drawn = false;
    }
    rest.tell(is_waiting || !layer.is_drawn);

    let finished = pass.finish(context.render_device(), cache, &layer);
    let stroke = Stroke {
        name: "voxels",
        pipelines: &[pipelines.show],
        before: Some(&finished),
        onto: target.get_color_attachment(),
        depth: (look != Look::Flat).then(|| depth.get_attachment(StoreOp::Store)),
        size: layer.pixels(),
    };
    paint(&mut context, group, stroke);
}
