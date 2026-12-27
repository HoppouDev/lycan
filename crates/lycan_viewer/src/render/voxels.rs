//! Sends rays through the voxels, and shows them together with the people.

use crate::colors;
use bevy::asset::load_embedded_asset;
use bevy::camera::Viewport;
use bevy::core_pipeline::FullscreenShader;
use bevy::core_pipeline::core_3d::CORE_3D_DEPTH_FORMAT;
use bevy::core_pipeline::prepass::ViewPrepassTextures;
use bevy::image::ToExtents;
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::diagnostic::RecordDiagnostics;
use bevy::render::extract_component::{ComponentUniforms, DynamicUniformIndex, ExtractComponent};
use bevy::render::render_resource::binding_types::{
    sampler, storage_buffer_read_only_sized, texture_2d, texture_3d, texture_depth_2d,
    uniform_buffer,
};
use bevy::render::render_resource::{
    BindGroup, BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, BlendComponent,
    BlendFactor, BlendOperation, BlendState, CachedRenderPipelineId, ColorTargetState, ColorWrites,
    CompareFunction, DepthBiasState, DepthStencilState, FilterMode, FragmentState, LoadOp,
    Operations, PipelineCache, RenderPassColorAttachment, RenderPassDepthStencilAttachment,
    RenderPassDescriptor, RenderPipeline, RenderPipelineDescriptor, Sampler, SamplerBindingType,
    SamplerDescriptor, ShaderStages, ShaderType, StencilState, StoreOp, TextureDataOrder,
    TextureDescriptor, TextureDimension, TextureFormat, TextureSampleType, TextureUsages,
    TextureView, TextureViewDescriptor,
};
use bevy::render::renderer::{RenderContext, RenderDevice, RenderQueue, ViewQuery};
use bevy::render::view::{
    ViewDepthStencilTexture, ViewTarget, ViewUniform, ViewUniformOffset, ViewUniforms,
};

use super::layer::{Layer, Rest, half};
use crate::volume::Textures;

/// Is how many colors the shader blends between.
const COLORS: u32 = 256;

/// Is how voxels look.
#[derive(Clone, Component, Copy, Debug, Default, Eq, ExtractComponent, PartialEq, Reflect)]
#[extract_app(RenderApp)]
pub enum Look {
    /// Shows a solid shape with light and shadow.
    #[default]
    Surface,
    /// Shows a glow that can be seen through.
    Fog,
    /// Shows how much time each column has in all, for a view from above without perspective.
    Flat,
}

impl Look {
    /// Returns how many frames are averaged, after which more make no visible difference.
    pub(crate) fn frames(self) -> u32 {
        match self {
            // Light comes from many directions, and each frame only follows two of them.
            Look::Surface => 64,
            Look::Fog | Look::Flat => 16,
        }
    }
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
    pub(crate) step: f32,
    pub(crate) scale: Vec2,
}

/// Has what both looks need for each frame.
#[derive(Debug, Resource)]
pub(super) struct Pass {
    layout: BindGroupLayoutDescriptor,
    /// Is for the picture from the pass before.
    before_layout: BindGroupLayoutDescriptor,
    /// Is for a picture together with its depth.
    solid_layout: BindGroupLayoutDescriptor,
    surface: CachedRenderPipelineId,
    /// Draws fog for every fourth pixel in both directions.
    fog_of_4: CachedRenderPipelineId,
    /// Fill every second pixel, first by blending and then with rays.
    fog_of_2: [CachedRenderPipelineId; 2],
    /// Fill all pixels in the same way.
    fog: [CachedRenderPipelineId; 2],
    show_surface: CachedRenderPipelineId,
    show_fog: CachedRenderPipelineId,
    /// Draws columns, and shows them.
    flat: [CachedRenderPipelineId; 2],
    sampler: Sampler,
    viridis: TextureView,
}

/// Creates the pipelines.
pub(super) fn prepare(
    mut commands: Commands,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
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
                texture_2d(filterable),
            ),
        ),
    );
    let picture = texture_2d(TextureSampleType::Float { filterable: false });
    let before_layout = BindGroupLayoutDescriptor::new(
        "picture before",
        &BindGroupLayoutEntries::single(ShaderStages::FRAGMENT, picture),
    );
    let solid_layout = BindGroupLayoutDescriptor::new(
        "surface before",
        &BindGroupLayoutEntries::sequential(ShaderStages::FRAGMENT, (picture, texture_depth_2d())),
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
                    blend,
                    write_mask: ColorWrites::ALL,
                })],
                ..default()
            }),
            depth_stencil,
            ..default()
        })
    };
    let alone = || vec![layout.clone()];
    let after = |before: &BindGroupLayoutDescriptor| vec![layout.clone(), before.clone()];
    let depth = |compare, writes| {
        Some(DepthStencilState {
            format: CORE_3D_DEPTH_FORMAT,
            depth_write_enabled: Some(writes),
            depth_compare: Some(compare),
            stencil: StencilState::default(),
            bias: DepthBiasState::default(),
        })
    };
    // Every frame counts for the average, whatever is in front.
    let any = depth(CompareFunction::Always, true);
    let nearest = depth(CompareFunction::GreaterEqual, true);
    // Passes are at a depth of 0, so those that fill pixels keep later ones away from them.
    let unfilled = depth(CompareFunction::Less, false);
    let share = BlendComponent {
        src_factor: BlendFactor::Constant,
        dst_factor: BlendFactor::OneMinusConstant,
        operation: BlendOperation::Add,
    };
    let average = BlendState {
        color: share,
        alpha: share,
    };
    let [average, over] = [average, BlendState::PREMULTIPLIED_ALPHA_BLENDING].map(Some);
    commands.insert_resource(Pass {
        surface: pipeline("surface", alone(), average, any.clone()),
        fog_of_4: pipeline("fog_of_4", alone(), None, None),
        fog_of_2: [
            pipeline("blend_of_4", after(&before_layout), None, any.clone()),
            pipeline("fog_of_2", alone(), None, unfilled.clone()),
        ],
        fog: [
            pipeline("blend_of_2", after(&before_layout), average, any),
            pipeline("fog", alone(), average, unfilled),
        ],
        show_surface: pipeline("show_surface", after(&solid_layout), over, nearest),
        show_fog: pipeline("show_fog", after(&before_layout), over, None),
        flat: [
            pipeline("flat", alone(), average, None),
            pipeline("show_flat", after(&before_layout), over, None),
        ],
        layout,
        before_layout,
        solid_layout,
        sampler: device.create_sampler(&SamplerDescriptor {
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            ..default()
        }),
        viridis: create_viridis(&device, &queue),
    });
}

/// Creates a texture that has all colors in a row.
fn create_viridis(device: &RenderDevice, queue: &RenderQueue) -> TextureView {
    let colors = (0..COLORS).flat_map(|index| {
        let [red, green, blue] = colors::heat_at_night(index as f32 / (COLORS - 1) as f32);
        [red, green, blue, u8::MAX]
    });
    let viridis = device.create_texture_with_data(
        queue,
        &TextureDescriptor {
            label: Some("viridis"),
            size: UVec2::new(COLORS, 1).to_extents(),
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba8UnormSrgb,
            usage: TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        },
        TextureDataOrder::default(),
        &colors.collect::<Vec<u8>>(),
    );
    viridis.create_view(&TextureViewDescriptor::default())
}

/// Is one pass that fills a picture.
struct Stroke<'a> {
    /// Is one of [`PASSES`](super::PASSES).
    name: &'static str,
    /// Each fill the picture in this order.
    pipelines: &'a [&'a RenderPipeline],
    /// Has what the pass before drew.
    before: Option<&'a BindGroup>,
    onto: RenderPassColorAttachment<'a>,
    depth: Option<RenderPassDepthStencilAttachment<'a>>,
    size: UVec2,
    /// Is how much the pass counts, if it adds to an average.
    share: f32,
}

/// Fills a picture. `group` has what all passes of a view need.
fn paint(context: &mut RenderContext, group: (&BindGroup, [u32; 2]), stroke: Stroke) {
    let recorder = context.diagnostic_recorder();
    let recorder = recorder.as_deref();
    let mut drawing = context.begin_tracked_render_pass(RenderPassDescriptor {
        label: Some(stroke.name),
        color_attachments: &[Some(stroke.onto)],
        depth_stencil_attachment: stroke.depth,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    let span = recorder.pass_span(&mut drawing, stroke.name);
    drawing.set_camera_viewport(&Viewport {
        physical_size: stroke.size,
        ..default()
    });
    drawing.set_bind_group(0, group.0, &group.1);
    if let Some(before) = stroke.before {
        drawing.set_bind_group(1, before, &[]);
    }
    let share = stroke.share;
    drawing.set_blend_constant(LinearRgba::new(share, share, share, share));
    for pipeline in stroke.pipelines {
        drawing.set_render_pipeline(pipeline);
        drawing.draw(0..3, 0..1);
    }
    span.end(&mut drawing);
}

/// Returns a picture to draw onto.
fn onto(view: &TextureView, is_first: bool) -> RenderPassColorAttachment<'_> {
    RenderPassColorAttachment {
        view,
        depth_slice: None,
        resolve_target: None,
        ops: Operations {
            load: match is_first {
                true => LoadOp::Clear(LinearRgba::NONE.into()),
                false => LoadOp::Load,
            },
            store: StoreOp::Store,
        },
    }
}

/// Returns a depth that starts at the same value everywhere.
fn cleared(view: &TextureView, depth: f32) -> RenderPassDepthStencilAttachment<'_> {
    RenderPassDepthStencilAttachment {
        view,
        depth_ops: Some(Operations {
            load: LoadOp::Clear(depth),
            store: StoreOp::Store,
        }),
        stencil_ops: None,
    }
}

/// Draws the fog of a layer for every fourth pixel in both directions, and then for every second one.
///
/// The second pass needs its pipelines, and the picture from the first pass.
fn draw_coarse(
    context: &mut RenderContext,
    group: (&BindGroup, [u32; 2]),
    layer: &Layer,
    of_4: &RenderPipeline,
    of_2: (&[&RenderPipeline], &BindGroup),
) {
    let size = half(layer.pixels());
    let first = Stroke {
        name: "coarse",
        pipelines: &[of_4],
        before: None,
        onto: onto(&layer.coarse[1], true),
        depth: None,
        size: half(size),
        share: 1.0,
    };
    paint(context, group, first);
    let second = Stroke {
        name: "coarse",
        pipelines: of_2.0,
        before: Some(of_2.1),
        onto: onto(&layer.coarse[0], true),
        depth: Some(cleared(&layer.coarse_depth, 1.0)),
        size,
        share: 1.0,
    };
    paint(context, group, second);
}

/// Draws the voxels for a camera, and sends rays only when they would find something new.
pub(super) fn draw(
    view: ViewQuery<(
        &ViewTarget,
        &ViewDepthStencilTexture,
        &ViewPrepassTextures,
        &ViewUniformOffset,
        &DynamicUniformIndex<Rays>,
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
    let (target, depth, prepass, view, index, look, rest, mut layer) = view.into_inner();
    let is_solid = *look == Look::Surface;
    let find = |pipeline| cache.get_render_pipeline(pipeline);
    let found = || {
        let [blend_of_4, fog_of_2] = pass.fog_of_2;
        let of_2 = [find(blend_of_4)?, find(fog_of_2)?];
        let fog = [find(pass.fog[0])?, find(pass.fog[1])?];
        let alone = match look {
            Look::Surface => pass.surface,
            Look::Fog => pass.fog_of_4,
            Look::Flat => pass.flat[0],
        };
        let show = match look {
            Look::Surface => pass.show_surface,
            Look::Fog => pass.show_fog,
            Look::Flat => pass.flat[1],
        };
        Some((find(alone)?, of_2, fog, find(show)?))
    };
    let Some((alone, of_2, fog, show)) = found() else {
        rest.tell(0);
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
                &pass.viridis,
            )),
        ))
    };
    let Some(group) = group() else {
        return;
    };
    let before = |picture: &TextureView| {
        device.create_bind_group(
            "picture before",
            &cache.get_bind_group_layout(&pass.before_layout),
            &BindGroupEntries::single(picture),
        )
    };
    let [from_2, from_4] = layer.coarse.each_ref().map(before);
    let finished = match is_solid {
        true => device.create_bind_group(
            "surface before",
            &cache.get_bind_group_layout(&pass.solid_layout),
            &BindGroupEntries::sequential((&layer.color, &layer.depth)),
        ),
        false => before(&layer.color),
    };
    let group = (&group, [view.offset, index.index()]);

    let size = layer.pixels();
    if layer.frames <= rest.voxel_frames {
        let last = Stroke {
            name: "layer",
            pipelines: &[alone],
            before: None,
            onto: onto(&layer.color, layer.frames == 0),
            depth: is_solid.then(|| cleared(&layer.depth, 0.0)),
            size,
            // The first frame only shows the voxels at once, so the second one replaces it.
            share: 1.0 / layer.frames.max(1) as f32,
        };
        if *look != Look::Fog {
            paint(&mut context, group, last);
        } else {
            draw_coarse(&mut context, group, &layer, alone, (&of_2, &from_4));
            let last = Stroke {
                pipelines: &fog,
                before: Some(&from_2),
                depth: Some(cleared(&layer.depth, 1.0)),
                ..last
            };
            paint(&mut context, group, last);
        }
        layer.frames += 1;
    }
    rest.tell(layer.frames);

    let stroke = Stroke {
        name: "voxels",
        pipelines: &[show],
        before: Some(&finished),
        onto: target.get_color_attachment(),
        depth: is_solid.then(|| depth.get_attachment(StoreOp::Store)),
        size,
        share: 1.0,
    };
    paint(&mut context, group, stroke);
}
