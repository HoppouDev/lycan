//! Sends a ray through the voxels for each pixel.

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
use bevy::render::render_resource::binding_types::{
    sampler, storage_buffer_read_only_sized, texture_3d, texture_depth_2d, uniform_buffer,
};
use bevy::render::render_resource::{
    BindGroup, BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, BlendState,
    Buffer, BufferInitDescriptor, BufferUsages, CachedRenderPipelineId, ColorTargetState,
    ColorWrites, CompareFunction, DepthBiasState, DepthStencilState, FilterMode, FragmentState,
    PipelineCache, RenderPassDescriptor, RenderPipelineDescriptor, Sampler, SamplerBindingType,
    SamplerDescriptor, ShaderStages, ShaderType, StencilState, StoreOp, TextureFormat,
    TextureSampleType,
};
use bevy::render::renderer::{RenderContext, RenderDevice, ViewQuery};
use bevy::render::view::{
    ViewDepthStencilTexture, ViewTarget, ViewUniform, ViewUniformOffset, ViewUniforms,
};
use bytemuck::cast_slice;

use super::Skipped;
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
#[derive(Clone, Component, Copy, Debug, Default, ExtractComponent, ShaderType)]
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
    pub(crate) frame: u32,
}

/// Has what both looks need for each frame.
#[derive(Debug, Resource)]
pub(super) struct Pass {
    layout: BindGroupLayoutDescriptor,
    surface: CachedRenderPipelineId,
    fog: CachedRenderPipelineId,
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
    let shader = load_embedded_asset!(assets.as_ref(), "voxels.wesl");
    let pipeline = |entry: &'static str, blend, depth_stencil| {
        cache.queue_render_pipeline(RenderPipelineDescriptor {
            label: Some(entry.into()),
            layout: vec![layout.clone()],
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
    let solid = DepthStencilState {
        format: CORE_3D_DEPTH_FORMAT,
        depth_write_enabled: Some(true),
        depth_compare: Some(CompareFunction::GreaterEqual),
        stencil: StencilState::default(),
        bias: DepthBiasState::default(),
    };
    let colors: Vec<[f32; 4]> = (0..COLORS)
        .map(|index| {
            let heat = colors::heat_at_night(index as f32 / (COLORS - 1) as f32);
            color(heat).to_linear().to_f32_array()
        })
        .collect();
    commands.insert_resource(Pass {
        surface: pipeline("surface", BlendState::ALPHA_BLENDING, Some(solid)),
        fog: pipeline("fog", BlendState::PREMULTIPLIED_ALPHA_BLENDING, None),
        layout,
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

/// Draws the voxels for a camera.
pub(super) fn draw(
    view: ViewQuery<(
        &ViewTarget,
        &ViewDepthStencilTexture,
        &ViewPrepassTextures,
        &ViewUniformOffset,
        &DynamicUniformIndex<Rays>,
        &Look,
        &ExtractedCamera,
        Option<&MainPassResolutionOverride>,
    )>,
    pass: Option<Res<Pass>>,
    textures: Option<Res<Textures>>,
    cache: Res<PipelineCache>,
    views: Res<ViewUniforms>,
    rays: Res<ComponentUniforms<Rays>>,
    skipped: Res<Skipped>,
    mut context: RenderContext,
) {
    let (Some(pass), Some(textures)) = (pass, textures) else {
        return;
    };
    let (target, depth, prepass, view, index, look, camera, halved) = view.into_inner();
    let pipeline = match look {
        Look::Surface => pass.surface,
        Look::Fog => pass.fog,
    };
    let Some(pipeline) = cache.get_render_pipeline(pipeline) else {
        skipped.set();
        return;
    };
    let group = || -> Option<BindGroup> {
        Some(context.render_device().create_bind_group(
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
    let solid = (*look == Look::Surface).then(|| depth.get_attachment(StoreOp::Store));
    let recorder = context.diagnostic_recorder();
    let recorder = recorder.as_deref();
    let mut drawing = context.begin_tracked_render_pass(RenderPassDescriptor {
        label: Some("voxels"),
        color_attachments: &[Some(target.get_color_attachment())],
        depth_stencil_attachment: solid,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    let span = recorder.pass_span(&mut drawing, "voxels");
    let viewport = Viewport::from_viewport_and_override(camera.viewport.as_ref(), halved);
    if let Some(viewport) = &viewport {
        drawing.set_camera_viewport(viewport);
    }
    drawing.set_render_pipeline(pipeline);
    drawing.set_bind_group(0, &group, &[view.offset, index.index()]);
    drawing.draw(0..3, 0..1);
    span.end(&mut drawing);
}
