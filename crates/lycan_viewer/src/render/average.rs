//! Averages the frames of a view that rests, which smooths figures and trails.

use bevy::asset::load_embedded_asset;
use bevy::camera::MainPassResolutionOverride;
use bevy::core_pipeline::FullscreenShader;
use bevy::prelude::*;
use bevy::render::diagnostic::RecordDiagnostics;
use bevy::render::render_resource::binding_types::texture_2d;
use bevy::render::render_resource::{
    BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, BlendComponent,
    BlendFactor, BlendOperation, BlendState, CachedRenderPipelineId, ColorTargetState, ColorWrites,
    Extent3d, FragmentState, LoadOp, Operations, PipelineCache, RenderPassColorAttachment,
    RenderPassDescriptor, RenderPipelineDescriptor, ShaderStages, StoreOp, TextureDescriptor,
    TextureDimension, TextureFormat, TextureSampleType, TextureUsages, TextureView,
    TextureViewDescriptor,
};
use bevy::render::renderer::{RenderContext, RenderDevice, ViewQuery};
use bevy::render::view::ViewTarget;

use super::{Rays, Rest};

/// Is exact enough to add the few frames that `STILL` in `camera.rs` allows.
const SUM_FORMAT: TextureFormat = TextureFormat::Rgba16Float;

/// Has the sum of all frames since a view rests.
#[derive(Component, Debug)]
pub(super) struct Sum {
    size: Extent3d,
    view: TextureView,
}

/// Has the pipelines that add frames and show their average.
#[derive(Debug, Resource)]
pub(super) struct Pass {
    layout: BindGroupLayoutDescriptor,
    enlarge: CachedRenderPipelineId,
    add: CachedRenderPipelineId,
    show: CachedRenderPipelineId,
    /// Is for a frame together with the sum.
    both_layout: BindGroupLayoutDescriptor,
    follow: CachedRenderPipelineId,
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
    let both_layout = BindGroupLayoutDescriptor::new(
        "average with sum",
        &BindGroupLayoutEntries::sequential(ShaderStages::FRAGMENT, (picture, picture)),
    );
    let shader = load_embedded_asset!(assets.as_ref(), "average.wesl");
    let pipeline = |entry: &'static str, layout: &BindGroupLayoutDescriptor, format, blend| {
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
        enlarge: pipeline("enlarge", &layout, TextureFormat::Rgba16Float, None),
        add: pipeline(
            "add",
            &layout,
            SUM_FORMAT,
            Some(BlendState {
                color: sum,
                alpha: sum,
            }),
        ),
        show: pipeline("show", &layout, TextureFormat::Rgba16Float, None),
        follow: pipeline("follow", &both_layout, TextureFormat::Rgba16Float, None),
        layout,
        both_layout,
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
///
/// While the map moves, the sum only has the last average.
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
    let pipelines = [pass.enlarge, pass.add, pass.show, pass.follow];
    let pipelines = pipelines.map(|pipeline| cache.get_render_pipeline(pipeline));
    let [Some(enlarge), Some(add), Some(show), Some(follow)] = pipelines else {
        rest.tell(0);
        return;
    };
    let clear = LoadOp::Clear(LinearRgba::NONE.into());
    let load = match rest.frame {
        1 => clear,
        _ => LoadOp::Load,
    };
    let written = target.post_process_write();
    let steps = match halved {
        Some(_) => &[(enlarge, written.source, written.destination, LoadOp::Load)][..],
        None if rest.is_live && rest.frame > 1 => &[
            (follow, written.source, written.destination, LoadOp::Load),
            (add, written.destination, &sum.view, clear),
        ],
        None => &[
            (add, written.source, &sum.view, load),
            (show, &sum.view, written.destination, LoadOp::Load),
        ],
    };
    let recorder = context.diagnostic_recorder();
    let recorder = recorder.as_deref();
    for &(pipeline, from, to, load) in steps {
        let device = context.render_device();
        let group = match std::ptr::eq(pipeline, follow) {
            true => device.create_bind_group(
                "average with sum",
                &cache.get_bind_group_layout(&pass.both_layout),
                &BindGroupEntries::sequential((from, &sum.view)),
            ),
            false => device.create_bind_group(
                "average",
                &cache.get_bind_group_layout(&pass.layout),
                &BindGroupEntries::single(from),
            ),
        };
        let mut drawing = context.begin_tracked_render_pass(RenderPassDescriptor {
            label: Some("average"),
            color_attachments: &[Some(RenderPassColorAttachment {
                view: to,
                depth_slice: None,
                resolve_target: None,
                ops: Operations {
                    load,
                    store: StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        let span = recorder.pass_span(&mut drawing, "average");
        drawing.set_render_pipeline(pipeline);
        drawing.set_bind_group(0, &group, &[]);
        drawing.draw(0..3, 0..1);
        span.end(&mut drawing);
    }
}
