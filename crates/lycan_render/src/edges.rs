//! Enlarges frames with half of the resolution, helps Bevy's SMAA to make edges smooth, and shows the result.
//!
//! SMAA needs other colors than Bevy gives it.

use bevy::anti_alias::smaa::Smaa;
use bevy::asset::load_embedded_asset;
use bevy::camera::MainPassResolutionOverride;
use bevy::core_pipeline::FullscreenShader;
use bevy::prelude::*;
use bevy::render::camera::ExtractedCamera;
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::binding_types::texture_2d;
use bevy::render::render_resource::{
    BindGroup, BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries,
    CachedRenderPipelineId, ColorTargetState, ColorWrites, FragmentState, PipelineCache,
    RenderPipeline, RenderPipelineDescriptor, ShaderStages, TextureFormat, TextureSampleType,
    TextureView,
};
use bevy::render::renderer::{RenderContext, RenderDevice, ViewQuery};
use bevy::render::texture::GpuImage;
use bevy::render::view::ViewTarget;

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
        &BindGroupLayoutEntries::single(ShaderStages::FRAGMENT, picture),
    );
    let shader = load_embedded_asset!(assets.as_ref(), "edges.wesl");
    let pipeline = |entry: &'static str, format| {
        cache.queue_render_pipeline(RenderPipelineDescriptor {
            label: Some(entry.into()),
            layout: vec![layout.clone()],
            vertex: fullscreen.to_vertex_state(),
            fragment: Some(FragmentState {
                shader: shader.clone(),
                entry_point: Some(entry.into()),
                targets: vec![Some(ColorTargetState {
                    format,
                    blend: None,
                    write_mask: ColorWrites::ALL,
                })],
                ..default()
            }),
            ..default()
        })
    };
    commands.insert_resource(Pass {
        enlarge: pipeline("enlarge", TextureFormat::Rgba16Float),
        bend: pipeline("bend", TextureFormat::Rgba16Float),
        plain: pipeline("plain", TextureFormat::Rgba8UnormSrgb),
        unbend: pipeline("unbend", TextureFormat::Rgba8UnormSrgb),
        layout,
    });
}

/// Enlarges a frame that only fills a quarter of the picture.
pub(super) fn enlarge(
    view: ViewQuery<(&ViewTarget, &Rest), With<MainPassResolutionOverride>>,
    pass: Option<Res<Pass>>,
    cache: Res<PipelineCache>,
    mut context: RenderContext,
) {
    let Some(pass) = pass else { return };
    let (target, rest) = view.into_inner();
    let Some(pipeline) = cache.get_render_pipeline(pass.enlarge) else {
        rest.tell(true);
        return;
    };
    pass.repaint(target, &cache, &mut context, ("enlarge", pipeline));
}

/// Bends the colors for SMAA, which otherwise misses edges in the dark.
pub(super) fn bend(
    view: ViewQuery<&ViewTarget, With<Smaa>>,
    pass: Option<Res<Pass>>,
    cache: Res<PipelineCache>,
    mut context: RenderContext,
) {
    if let Some(pass) = pass
        && let Some([bend, _]) = pass.bent(&cache)
    {
        let target = view.into_inner();
        pass.repaint(target, &cache, &mut context, ("smaa colors", bend));
    }
}

/// Shows the picture of a view, unless a single pass has drawn all of it already.
pub(super) fn finish(
    view: ViewQuery<(&ViewTarget, &ExtractedCamera, &Layer, &Rest, Has<Smaa>)>,
    pass: Option<Res<Pass>>,
    cache: Res<PipelineCache>,
    images: Res<RenderAssets<GpuImage>>,
    mut context: RenderContext,
) {
    let (target, camera, layer, rest, is_smooth) = view.into_inner();
    let (Some(pass), Some(onto)) = (pass, shown(target, camera, &images)) else {
        return;
    };
    if layer.is_alone {
        return;
    }
    let bent = pass.bent(&cache).filter(|_| is_smooth);
    let plain = || cache.get_render_pipeline(pass.plain);
    let Some(pipeline) = bent.map(|[_, unbend]| unbend).or_else(plain) else {
        rest.tell(true);
        return;
    };
    let size = target.main_texture().size();
    let group = pass.bind(context.render_device(), &cache, target.main_texture_view());
    let stroke = Stroke {
        name: "finish",
        pipelines: &[pipeline],
        before: None,
        onto: emptied(onto),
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
        cache: &PipelineCache,
        context: &mut RenderContext,
        (name, pipeline): (&'static str, &RenderPipeline),
    ) {
        let size = target.main_texture().size();
        let written = target.post_process_write();
        let group = self.bind(context.render_device(), cache, written.source);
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

    fn bind(&self, device: &RenderDevice, cache: &PipelineCache, from: &TextureView) -> BindGroup {
        device.create_bind_group(
            "edges",
            &cache.get_bind_group_layout(&self.layout),
            &BindGroupEntries::single(from),
        )
    }
}
