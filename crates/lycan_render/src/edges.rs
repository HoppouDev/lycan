//! Enlarges frames with a lower resolution, helps Bevy's SMAA to make edges smooth, and shows the result.
//!
//! SMAA needs other colors than Bevy gives it.

use bevy::anti_alias::smaa::Smaa;
use bevy::asset::load_embedded_asset;
use bevy::camera::MainPassResolutionOverride;
use bevy::core_pipeline::FullscreenShader;
use bevy::prelude::*;
use bevy::render::camera::ExtractedCamera;
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::binding_types::{texture_2d, uniform_buffer};
use bevy::render::render_resource::{
    BindGroup, BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, BlendState,
    CachedRenderPipelineId, ColorTargetState, ColorWrites, FragmentState, LoadOp, PipelineCache,
    RenderPipeline, RenderPipelineDescriptor, ShaderStages, TextureFormat, TextureSampleType,
    TextureView, UniformBuffer,
};
use bevy::render::renderer::{RenderContext, RenderDevice, RenderQueue, ViewQuery};
use bevy::render::texture::GpuImage;
use bevy::render::view::ViewTarget;

use crate::colors;
use crate::finish::shown;
use crate::layer::Layer;
use crate::rest::Rest;
use crate::stroke::{Stroke, emptied, kept, paint};

/// Has the pipelines that enlarge frames and bend their colors.
#[derive(Debug, Resource)]
pub(super) struct Pass {
    layout: BindGroupLayoutDescriptor,
    enlarge: CachedRenderPipelineId,
    bend: CachedRenderPipelineId,
    /// Shows the picture as it is.
    plain: CachedRenderPipelineId,
    /// Shows it when only some of its pixels are drawn.
    plain_enlarged: CachedRenderPipelineId,
    /// Shows it after its colors were bent.
    unbend: CachedRenderPipelineId,
}

/// Creates the pipelines.
pub(super) fn prepare(
    mut commands: Commands,
    assets: Res<AssetServer>,
    fullscreen: Res<FullscreenShader>,
    cache: Res<PipelineCache>,
) {
    let picture = texture_2d(TextureSampleType::Float { filterable: false });
    let layout = BindGroupLayoutDescriptor::new(
        "edges",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::FRAGMENT,
            (picture, uniform_buffer::<UVec2>(false)),
        ),
    );
    let shader = load_embedded_asset!(assets.as_ref(), "edges.wesl");
    let pipeline = |entry: &'static str, format, blend| {
        cache.queue_render_pipeline(RenderPipelineDescriptor {
            label: Some(entry.into()),
            layout: vec![layout.clone()],
            vertex: fullscreen.to_vertex_state(),
            fragment: Some(FragmentState {
                shader: shader.clone(),
                entry_point: Some(entry.into()),
                targets: vec![Some(ColorTargetState {
                    format,
                    blend,
                    write_mask: ColorWrites::ALL,
                })],
                ..default()
            }),
            ..default()
        })
    };
    commands.insert_resource(Pass {
        enlarge: pipeline("enlarge", TextureFormat::Rgba16Float, None),
        bend: pipeline("bend", TextureFormat::Rgba16Float, None),
        plain: pipeline("plain", TextureFormat::Rgba8UnormSrgb, None),
        // A map alone leaves room for the night behind it.
        plain_enlarged: pipeline(
            "plain_enlarged",
            TextureFormat::Rgba8UnormSrgb,
            Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING),
        ),
        unbend: pipeline("unbend", TextureFormat::Rgba8UnormSrgb, None),
        layout,
    });
}

/// Enlarges a frame that only fills a part of the picture, before its edges get smooth.
///
/// Without that, [`finish`] does it on its own.
pub(super) fn enlarge(
    view: ViewQuery<(&ViewTarget, &Rest, &MainPassResolutionOverride), With<Smaa>>,
    pass: Option<Res<Pass>>,
    cache: Res<PipelineCache>,
    queue: Res<RenderQueue>,
    mut context: RenderContext,
) {
    let Some(pass) = pass else { return };
    let (target, rest, drawn) = view.into_inner();
    let Some(pipeline) = cache.get_render_pipeline(pass.enlarge) else {
        rest.tell(true);
        return;
    };
    let pipeline = ("enlarge", pipeline);
    pass.repaint(target, (&cache, &queue), &mut context, pipeline, drawn.0);
}

/// Bends the colors for SMAA, which otherwise misses edges in the dark.
pub(super) fn bend(
    view: ViewQuery<&ViewTarget, With<Smaa>>,
    pass: Option<Res<Pass>>,
    cache: Res<PipelineCache>,
    queue: Res<RenderQueue>,
    mut context: RenderContext,
) {
    if let Some(pass) = pass
        && let Some([bend, _]) = pass.bent(&cache)
    {
        let target = view.into_inner();
        let pipeline = ("smaa colors", bend);
        pass.repaint(target, (&cache, &queue), &mut context, pipeline, UVec2::ONE);
    }
}

/// Shows the picture of a view, unless a single pass has drawn all of it already.
pub(super) fn finish(
    view: ViewQuery<(
        &ViewTarget,
        &ExtractedCamera,
        &Layer,
        &Rest,
        Has<Smaa>,
        Option<&MainPassResolutionOverride>,
    )>,
    pass: Option<Res<Pass>>,
    (cache, queue): (Res<PipelineCache>, Res<RenderQueue>),
    images: Res<RenderAssets<GpuImage>>,
    mut context: RenderContext,
) {
    let (target, camera, layer, rest, is_smooth, drawn) = view.into_inner();
    let (Some(pass), Some(onto)) = (pass, shown(target, camera, &images)) else {
        return;
    };
    if layer.is_alone && drawn.is_none() {
        return;
    }
    let bent = pass.bent(&cache).filter(|_| is_smooth);
    let drawn = drawn.filter(|_| !is_smooth).map(|drawn| drawn.0);
    let plain = match drawn {
        Some(_) => pass.plain_enlarged,
        None => pass.plain,
    };
    let plain = || cache.get_render_pipeline(plain);
    let Some(pipeline) = bent.map(|[_, unbend]| unbend).or_else(plain) else {
        rest.tell(true);
        return;
    };
    let size = target.main_texture().size();
    let picture = match layer.is_alone {
        true => &layer.map,
        false => target.main_texture_view(),
    };
    let drawn = drawn.unwrap_or(UVec2::ONE);
    let group = pass.bind(context.render_device(), (&cache, &queue), picture, drawn);
    let mut onto = emptied(onto);
    onto.ops.load = LoadOp::Clear(colors::color(colors::NIGHT).to_linear().into());
    let stroke = Stroke {
        name: "finish",
        pipelines: &[pipeline],
        before: None,
        onto,
        depth: None,
        size: uvec2(size.width, size.height),
    };
    paint(&mut context, (&group, &[]), stroke);
}

impl Pass {
    /// Returns what bends colors and what undoes that, once both are ready.
    fn bent<'a>(&self, cache: &'a PipelineCache) -> Option<[&'a RenderPipeline; 2]> {
        let pipeline = |id| cache.get_render_pipeline(id);
        Some([pipeline(self.bend)?, pipeline(self.unbend)?])
    }

    /// Replaces the picture of a view with what a pipeline makes of it.
    fn repaint(
        &self,
        target: &ViewTarget,
        sources: (&PipelineCache, &RenderQueue),
        context: &mut RenderContext,
        (name, pipeline): (&'static str, &RenderPipeline),
        drawn: UVec2,
    ) {
        let size = target.main_texture().size();
        let written = target.post_process_write();
        let group = self.bind(context.render_device(), sources, written.source, drawn);
        let stroke = Stroke {
            name,
            pipelines: &[pipeline],
            before: None,
            onto: kept(written.destination),
            depth: None,
            size: uvec2(size.width, size.height),
        };
        paint(context, (&group, &[]), stroke);
    }

    /// Binds a picture of which so many pixels are drawn, which only counts for enlarging it.
    fn bind(
        &self,
        device: &RenderDevice,
        (cache, queue): (&PipelineCache, &RenderQueue),
        from: &TextureView,
        drawn: UVec2,
    ) -> BindGroup {
        let mut drawn = UniformBuffer::from(drawn);
        drawn.write_buffer(device, queue);
        device.create_bind_group(
            "edges",
            &cache.get_bind_group_layout(&self.layout),
            &BindGroupEntries::sequential((from, &drawn)),
        )
    }
}
