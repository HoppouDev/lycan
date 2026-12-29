//! Averages the frames of a view that rests, which smooths figures and trails.
//!
//! A view with a map never rests, and the picture of the map is already an average by itself.
//! Single frames get smooth edges from Bevy's SMAA, which needs other colors than Bevy gives it.

use bevy::anti_alias::smaa::Smaa;
use bevy::asset::load_embedded_asset;
use bevy::camera::MainPassResolutionOverride;
use bevy::core_pipeline::FullscreenShader;
use bevy::prelude::*;
use bevy::render::render_resource::binding_types::texture_2d;
use bevy::render::render_resource::{
    BindGroup, BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, BlendComponent,
    BlendFactor, BlendOperation, BlendState, CachedRenderPipelineId, ColorTargetState, ColorWrites,
    Extent3d, FragmentState, PipelineCache, RenderPipelineDescriptor, ShaderStages,
    TextureDescriptor, TextureDimension, TextureFormat, TextureSampleType, TextureUsages,
    TextureView, TextureViewDescriptor,
};
use bevy::render::renderer::{RenderContext, RenderDevice, ViewQuery};
use bevy::render::view::ViewTarget;

use crate::rest::Rest;
use crate::stroke::{Stroke, emptied, kept, paint};
use crate::voxels::Rays;

/// Is exact enough to add the few frames that `STILL` allows.
const SUM_FORMAT: TextureFormat = TextureFormat::Rgba16Float;

/// Has the sum of all frames since a view rests.
#[derive(Component, Debug)]
pub(super) struct Sum {
    size: Extent3d,
    view: TextureView,
}

/// Has the pipelines that add frames, show their average, and bend the colors of single ones.
#[derive(Debug, Resource)]
pub(super) struct Pass {
    layout: BindGroupLayoutDescriptor,
    enlarge: CachedRenderPipelineId,
    add: CachedRenderPipelineId,
    show: CachedRenderPipelineId,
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
        "average",
        &BindGroupLayoutEntries::single(ShaderStages::FRAGMENT, picture),
    );
    let shader = load_embedded_asset!(assets.as_ref(), "average.wesl");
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
    let sum = BlendComponent {
        src_factor: BlendFactor::One,
        dst_factor: BlendFactor::One,
        operation: BlendOperation::Add,
    };
    commands.insert_resource(Pass {
        enlarge: pipeline("enlarge", TextureFormat::Rgba16Float, None),
        add: pipeline(
            "add",
            SUM_FORMAT,
            Some(BlendState {
                color: sum,
                alpha: sum,
            }),
        ),
        show: pipeline("show", TextureFormat::Rgba16Float, None),
        bend: pipeline("bend", TextureFormat::Rgba16Float, None),
        unbend: pipeline("unbend", TextureFormat::Rgba16Float, None),
        layout,
    });
}

/// Gives each view a sum in its size.
pub(super) fn create_sums(
    mut commands: Commands,
    device: Res<RenderDevice>,
    views: Query<(Entity, &ViewTarget, Option<&Sum>), With<Rays>>,
) {
    for (entity, target, sum) in &views {
        let size = target.main_texture().size();
        if sum.is_some_and(|sum| sum.size == size) {
            continue;
        }
        let texture = device.create_texture(&TextureDescriptor {
            label: Some("sum of frames"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: SUM_FORMAT,
            usage: TextureUsages::TEXTURE_BINDING | TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = texture.create_view(&TextureViewDescriptor::default());
        commands.entity(entity).insert(Sum { size, view });
    }
}

/// Adds the frame to the sum, and replaces it with the average. A halved frame is only enlarged.
pub(super) fn draw(
    view: ViewQuery<(
        &ViewTarget,
        &Sum,
        &Rest,
        Option<&MainPassResolutionOverride>,
    )>,
    pass: Option<Res<Pass>>,
    cache: Res<PipelineCache>,
    mut context: RenderContext,
) {
    let Some(pass) = pass else { return };
    let (target, sum, rest, halved) = view.into_inner();
    if rest.frame == 0 && halved.is_none() {
        return;
    }
    let pipelines = [pass.enlarge, pass.add, pass.show];
    let pipelines = pipelines.map(|pipeline| cache.get_render_pipeline(pipeline));
    let [Some(enlarge), Some(add), Some(show)] = pipelines else {
        rest.tell(0);
        return;
    };
    let written = target.post_process_write();
    let steps = match halved {
        Some(_) => vec![(enlarge, written.source, kept(written.destination))],
        None => {
            let onto = match rest.frame {
                1 => emptied(&sum.view),
                _ => kept(&sum.view),
            };
            vec![
                (add, written.source, onto),
                (show, &sum.view, kept(written.destination)),
            ]
        }
    };
    for (pipeline, from, onto) in steps {
        let group = pass.bind(context.render_device(), &cache, from);
        let stroke = Stroke {
            name: "average",
            pipelines: &[pipeline],
            before: None,
            onto,
            depth: None,
            size: uvec2(sum.size.width, sum.size.height),
            share: 1.0,
        };
        paint(&mut context, (&group, &[]), stroke);
    }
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
        let size = target.main_texture().size();
        let written = target.post_process_write();
        let group = self.bind(context.render_device(), cache, written.source);
        let stroke = Stroke {
            name: "smaa colors",
            pipelines: &[pipeline],
            before: None,
            onto: kept(written.destination),
            depth: None,
            size: uvec2(size.width, size.height),
            share: 1.0,
        };
        paint(context, (&group, &[]), stroke);
    }

    fn bind(&self, device: &RenderDevice, cache: &PipelineCache, from: &TextureView) -> BindGroup {
        device.create_bind_group(
            "average",
            &cache.get_bind_group_layout(&self.layout),
            &BindGroupEntries::single(from),
        )
    }
}
