//! Sends rays through the voxels, and shows them together with the people.

use crate::colors;
use bevy::asset::load_embedded_asset;
use bevy::camera::{MainPassResolutionOverride, Viewport};
use bevy::core_pipeline::FullscreenShader;
use bevy::core_pipeline::core_3d::CORE_3D_DEPTH_FORMAT;
use bevy::core_pipeline::prepass::ViewPrepassTextures;
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::camera::ExtractedCamera;
use bevy::render::diagnostic::RecordDiagnostics;
use bevy::render::extract_component::{ComponentUniforms, DynamicUniformIndex, ExtractComponent};
use bevy::render::render_phase::TrackedRenderPass;
use bevy::render::render_resource::binding_types::{
    sampler, storage_buffer_read_only_sized, texture_2d, texture_3d, texture_depth_2d,
    uniform_buffer,
};
use bevy::render::render_resource::{
    BindGroup, BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, BlendComponent,
    BlendFactor, BlendOperation, BlendState, Buffer, BufferInitDescriptor, BufferUsages,
    CachedRenderPipelineId, ColorTargetState, ColorWrites, CompareFunction, DepthBiasState,
    DepthStencilState, FilterMode, FragmentState, LoadOp, Operations, PipelineCache,
    RenderPassColorAttachment, RenderPassDepthStencilAttachment, RenderPassDescriptor,
    RenderPipeline, RenderPipelineDescriptor, Sampler, SamplerBindingType, SamplerDescriptor,
    ShaderStages, ShaderType, StencilState, StoreOp, TextureFormat, TextureSampleType,
};
use bevy::render::renderer::{RenderContext, RenderDevice, ViewQuery};
use bevy::render::view::{
    ViewDepthStencilTexture, ViewTarget, ViewUniform, ViewUniformOffset, ViewUniforms,
};
use bytemuck::cast_slice;

use super::layer::{FRAMES, Layer, Rest};
use crate::viewer::color;
use crate::volume::Textures;

/// Is how many colors the shader blends between.
const COLORS: usize = 256;

/// Is how voxels look.
#[derive(Clone, Component, Copy, Debug, Default, Eq, ExtractComponent, PartialEq, Reflect)]
#[extract_app(RenderApp)]
pub enum Look {
    /// Shows a solid shape with light and shadow.
    #[default]
    Surface,
    /// Shows a glow that can be seen through.
    Fog,
}

/// Says how a camera sees the voxels. The shader has the same fields and explains them.
#[derive(Clone, Component, Copy, Debug, Default, ExtractComponent, PartialEq, ShaderType)]
#[extract_app(RenderApp)]
pub(crate) struct Rays {
    pub(crate) low: Vec3,
    pub(crate) voxel: f32,
    pub(crate) blocks: UVec3,
    pub(crate) least: f32,
    pub(crate) bricks: UVec3,
    pub(crate) cold: f32,
    pub(crate) sun: Vec3,
    pub(crate) hot: f32,
    pub(crate) fog: f32,
    /// Is only known to the render world, as is the next one.
    pub(crate) frame: u32,
    pub(crate) aside: Vec2,
}

/// Has what both looks need for each frame.
#[derive(Debug, Resource)]
pub(super) struct Pass {
    layout: BindGroupLayoutDescriptor,
    /// Is for the textures of a [`Layer`].
    layer_layout: BindGroupLayoutDescriptor,
    surface: CachedRenderPipelineId,
    fog: CachedRenderPipelineId,
    show_surface: CachedRenderPipelineId,
    show_fog: CachedRenderPipelineId,
    sampler: Sampler,
    viridis: Buffer,
}

/// Creates the pipelines.
pub(super) fn prepare(
    mut commands: Commands,
    device: Res<RenderDevice>,
    assets: Res<AssetServer>,
    fullscreen: Res<FullscreenShader>,
    cache: Res<PipelineCache>,
) {
    let filterable = TextureSampleType::Float { filterable: true };
    let layout = BindGroupLayoutDescriptor::new(
        "voxels",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::FRAGMENT,
            (
                uniform_buffer::<ViewUniform>(true),
                uniform_buffer::<Rays>(true),
                storage_buffer_read_only_sized(false, None),
                texture_3d(filterable),
                texture_3d(filterable),
                sampler(SamplerBindingType::Filtering),
                texture_depth_2d(),
                storage_buffer_read_only_sized(false, None),
            ),
        ),
    );
    let layer_layout = BindGroupLayoutDescriptor::new(
        "layer",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::FRAGMENT,
            (
                texture_2d(TextureSampleType::Float { filterable: false }),
                texture_depth_2d(),
            ),
        ),
    );
    let shader = load_embedded_asset!(assets.as_ref(), "voxels.wesl");
    let pipeline = |entry: &'static str, groups, blend, depth_stencil| {
        cache.queue_render_pipeline(RenderPipelineDescriptor {
            label: Some(entry.into()),
            layout: groups,
            vertex: fullscreen.to_vertex_state(),
            fragment: Some(FragmentState {
                shader: shader.clone(),
                entry_point: Some(entry.into()),
                targets: vec![Some(ColorTargetState {
                    format: TextureFormat::Rgba16Float,
                    blend: Some(blend),
                    write_mask: ColorWrites::ALL,
                })],
                ..default()
            }),
            depth_stencil,
            ..default()
        })
    };
    let both = vec![layout.clone(), layer_layout.clone()];
    let depth = |compare| DepthStencilState {
        format: CORE_3D_DEPTH_FORMAT,
        depth_write_enabled: Some(true),
        depth_compare: Some(compare),
        stencil: StencilState::default(),
        bias: DepthBiasState::default(),
    };
    // Every frame counts for the average, whatever is in front.
    let any = depth(CompareFunction::Always);
    let nearest = depth(CompareFunction::GreaterEqual);
    let share = BlendComponent {
        src_factor: BlendFactor::Constant,
        dst_factor: BlendFactor::OneMinusConstant,
        operation: BlendOperation::Add,
    };
    let average = BlendState {
        color: share,
        alpha: share,
    };
    let over = BlendState::PREMULTIPLIED_ALPHA_BLENDING;
    let colors: Vec<[f32; 4]> = (0..COLORS)
        .map(|index| {
            let heat = colors::heat_at_night(index as f32 / (COLORS - 1) as f32);
            color(heat).to_linear().to_f32_array()
        })
        .collect();
    commands.insert_resource(Pass {
        surface: pipeline("surface", vec![layout.clone()], average, Some(any)),
        fog: pipeline("fog", vec![layout.clone()], average, None),
        show_surface: pipeline("show_surface", both.clone(), over, Some(nearest)),
        show_fog: pipeline("show_fog", both, over, None),
        layout,
        layer_layout,
        sampler: device.create_sampler(&SamplerDescriptor {
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            ..default()
        }),
        viridis: device.create_buffer_with_data(&BufferInitDescriptor {
            label: Some("viridis"),
            contents: cast_slice(&colors),
            usage: BufferUsages::STORAGE,
        }),
    });
}

/// Is what all passes for a view have in common.
struct Brush {
    viewport: Option<Viewport>,
    offsets: [u32; 2],
    group: BindGroup,
}

impl Brush {
    /// Fills the view with a pipeline.
    fn draw<'a>(&'a self, drawing: &mut TrackedRenderPass<'a>, pipeline: &'a RenderPipeline) {
        if let Some(viewport) = &self.viewport {
            drawing.set_camera_viewport(viewport);
        }
        drawing.set_render_pipeline(pipeline);
        drawing.set_bind_group(0, &self.group, &self.offsets);
        drawing.draw(0..3, 0..1);
    }
}

/// Draws the voxels for a camera, and sends rays only when they would find something new.
pub(super) fn draw(
    view: ViewQuery<(
        &ViewTarget,
        &ViewDepthStencilTexture,
        &ViewPrepassTextures,
        &ViewUniformOffset,
        &DynamicUniformIndex<Rays>,
        &ExtractedCamera,
        Option<&MainPassResolutionOverride>,
        &Look,
        &Rest,
        &mut Layer,
    )>,
    pass: Option<Res<Pass>>,
    textures: Option<Res<Textures>>,
    cache: Res<PipelineCache>,
    views: Res<ViewUniforms>,
    rays: Res<ComponentUniforms<Rays>>,
    mut context: RenderContext,
) {
    let (Some(pass), Some(textures)) = (pass, textures) else {
        return;
    };
    let (target, depth, prepass, view, index, camera, halved, look, rest, mut layer) =
        view.into_inner();
    let pipelines = match look {
        Look::Surface => [pass.surface, pass.show_surface],
        Look::Fog => [pass.fog, pass.show_fog],
    };
    let pipelines = pipelines.map(|pipeline| cache.get_render_pipeline(pipeline));
    let [Some(march), Some(show)] = pipelines else {
        rest.miss(FRAMES);
        return;
    };
    let device = context.render_device();
    let group = || -> Option<BindGroup> {
        Some(device.create_bind_group(
            "voxels",
            &cache.get_bind_group_layout(&pass.layout),
            &BindGroupEntries::sequential((
                views.uniforms.binding()?,
                rays.uniforms().binding()?,
                textures.nodes.as_entire_binding(),
                &textures.levels,
                &textures.corners,
                &pass.sampler,
                prepass.depth_only_view()?,
                pass.viridis.as_entire_binding(),
            )),
        ))
    };
    let Some(group) = group() else {
        return;
    };
    let layer_group = device.create_bind_group(
        "layer",
        &cache.get_bind_group_layout(&pass.layer_layout),
        &BindGroupEntries::sequential((&layer.color, &layer.depth)),
    );
    let is_solid = *look == Look::Surface;
    let brush = Brush {
        viewport: Viewport::from_viewport_and_override(camera.viewport.as_ref(), halved),
        offsets: [view.offset, index.index()],
        group,
    };
    if layer.frames <= FRAMES {
        add(&mut context, &mut layer, is_solid, &brush, march);
    }
    rest.miss((FRAMES + 1).saturating_sub(layer.frames));

    let recorder = context.diagnostic_recorder();
    let recorder = recorder.as_deref();
    let mut drawing = context.begin_tracked_render_pass(RenderPassDescriptor {
        label: Some("voxels"),
        color_attachments: &[Some(target.get_color_attachment())],
        depth_stencil_attachment: is_solid.then(|| depth.get_attachment(StoreOp::Store)),
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    let span = recorder.pass_span(&mut drawing, "voxels");
    drawing.set_bind_group(1, &layer_group, &[]);
    brush.draw(&mut drawing, show);
    span.end(&mut drawing);
}

/// Adds a frame of the voxels to the average in a layer.
fn add(
    context: &mut RenderContext,
    layer: &mut Layer,
    is_solid: bool,
    brush: &Brush,
    march: &RenderPipeline,
) {
    let recorder = context.diagnostic_recorder();
    let recorder = recorder.as_deref();
    let load = match layer.frames {
        0 => LoadOp::Clear(LinearRgba::NONE.into()),
        _ => LoadOp::Load,
    };
    let mut drawing = context.begin_tracked_render_pass(RenderPassDescriptor {
        label: Some("layer"),
        color_attachments: &[Some(RenderPassColorAttachment {
            view: &layer.color,
            depth_slice: None,
            resolve_target: None,
            ops: Operations {
                load,
                store: StoreOp::Store,
            },
        })],
        depth_stencil_attachment: is_solid.then_some(RenderPassDepthStencilAttachment {
            view: &layer.depth,
            depth_ops: Some(Operations {
                load: LoadOp::Clear(0.0),
                store: StoreOp::Store,
            }),
            stencil_ops: None,
        }),
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    let span = recorder.pass_span(&mut drawing, "layer");
    // The first frame only shows the voxels at once, so the second one replaces it.
    let share = 1.0 / layer.frames.max(1) as f32;
    drawing.set_blend_constant(LinearRgba::new(share, share, share, share));
    brush.draw(&mut drawing, march);
    span.end(&mut drawing);
    drop(drawing);
    layer.frames += 1;
}
