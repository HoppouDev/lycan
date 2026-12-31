//! Enlarges frames with half of the resolution, and helps Bevy's SMAA to make edges smooth.
//!
//! SMAA needs other colors than Bevy gives it.

use bevy::anti_alias::smaa::Smaa;
use bevy::asset::load_embedded_asset;
use bevy::camera::MainPassResolutionOverride;
use bevy::core_pipeline::FullscreenShader;
use bevy::prelude::*;
use bevy::render::render_resource::binding_types::texture_2d;
use bevy::render::render_resource::{
    BindGroup, BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries,
    CachedRenderPipelineId, ColorTargetState, ColorWrites, FragmentState, PipelineCache,
    RenderPipeline, RenderPipelineDescriptor, ShaderStages, TextureFormat, TextureSampleType,
    TextureView,
};
use bevy::render::renderer::{RenderContext, RenderDevice, ViewQuery};
use bevy::render::view::ViewTarget;

use crate::rest::Rest;
use crate::stroke::{Stroke, kept, paint};

/// Has the pipelines that enlarge frames and bend their colors.
#[derive(Debug, Resource)]
pub(super) struct Pass {
    layout: BindGroupLayoutDescriptor,
    enlarge: CachedRenderPipelineId,
    bend: CachedRenderPipelineId,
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
    let pipeline = |entry: &'static str| {
        cache.queue_render_pipeline(RenderPipelineDescriptor {
            label: Some(entry.into()),
            layout: vec![layout.clone()],
            vertex: fullscreen.to_vertex_state(),
            fragment: Some(FragmentState {
                shader: shader.clone(),
                entry_point: Some(entry.into()),
                targets: vec![Some(ColorTargetState {
                    format: TextureFormat::Rgba16Float,
                    blend: None,
                    write_mask: ColorWrites::ALL,
                })],
                ..default()
            }),
            ..default()
        })
    };
    commands.insert_resource(Pass {
        enlarge: pipeline("enlarge"),
        bend: pipeline("bend"),
        unbend: pipeline("unbend"),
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
    if let Some(pass) = pass {
        pass.recolor(view.into_inner(), &cache, &mut context, pass.bend);
    }
}

/// Gives the picture its own colors back after SMAA.
pub(super) fn unbend(
    view: ViewQuery<&ViewTarget, With<Smaa>>,
    pass: Option<Res<Pass>>,
    cache: Res<PipelineCache>,
    mut context: RenderContext,
) {
    if let Some(pass) = pass {
        pass.recolor(view.into_inner(), &cache, &mut context, pass.unbend);
    }
}

impl Pass {
    /// Replaces all colors of a view, once both directions are ready.
    fn recolor(
        &self,
        target: &ViewTarget,
        cache: &PipelineCache,
        context: &mut RenderContext,
        pipeline: CachedRenderPipelineId,
    ) {
        let both = [self.bend, self.unbend].map(|pipeline| cache.get_render_pipeline(pipeline));
        let ([Some(_), Some(_)], Some(pipeline)) = (both, cache.get_render_pipeline(pipeline))
        else {
            return;
        };
        self.repaint(target, cache, context, ("smaa colors", pipeline));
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
