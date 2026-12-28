//! Sends rays through the voxels, and shows them together with the people.

pub(super) mod textures;

use crate::colors;
use bevy::asset::load_embedded_asset;
use bevy::camera::Viewport;
use bevy::core_pipeline::FullscreenShader;
use bevy::core_pipeline::core_3d::CORE_3D_DEPTH_FORMAT;
use bevy::core_pipeline::prepass::ViewPrepassTextures;
use bevy::image::ToExtents;
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::camera::ExtractedCamera;
use bevy::render::diagnostic::RecordDiagnostics;
use bevy::render::extract_component::{ComponentUniforms, DynamicUniformIndex, ExtractComponent};
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::binding_types::{
    sampler, storage_buffer_read_only_sized, texture_2d, texture_3d, texture_cube,
    texture_depth_2d, uniform_buffer,
};
use bevy::render::render_resource::{
    BindGroup, BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, BlendComponent,
    BlendFactor, BlendOperation, BlendState, CachedRenderPipelineId, ColorTargetState, ColorWrites,
    CompareFunction, DepthBiasState, DepthStencilState, Extent3d, FilterMode, FragmentState,
    LoadOp, Operations, PipelineCache, RenderPassColorAttachment, RenderPassDepthStencilAttachment,
    RenderPassDescriptor, RenderPipeline, RenderPipelineDescriptor, Sampler, SamplerBindingType,
    SamplerDescriptor, ShaderStages, ShaderType, StencilState, StoreOp, TextureDataOrder,
    TextureDescriptor, TextureDimension, TextureFormat, TextureSampleType, TextureUsages,
    TextureView, TextureViewDescriptor, TextureViewDimension,
};
use bevy::render::renderer::{RenderContext, RenderDevice, RenderQueue, ViewQuery};
use bevy::render::sync_world::MainEntity;
use bevy::render::texture::GpuImage;
use bevy::render::view::{
    ViewDepthStencilTexture, ViewTarget, ViewUniform, ViewUniformOffset, ViewUniforms,
};

use crate::Textures;
use crate::layer::{Layer, half};
use crate::map::camera::{Backdrop, MapView};
use crate::rest::Rest;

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
    pub fn frames(self) -> u32 {
        match self {
            // Light comes from many directions, and each frame only follows two of them.
            Look::Surface => 64,
            Look::Fog | Look::Flat => 16,
        }
    }
}

/// Says how a camera sees the voxels, with the same fields as in the shader.
#[derive(Clone, Component, Copy, Debug, Default, ExtractComponent, PartialEq, ShaderType)]
#[extract_app(RenderApp)]
pub struct Rays {
    /// Is the lowest corner of the volume in meters.
    pub low: Vec3,
    /// Is the side of a voxel in meters.
    pub voxel: f32,
    /// Is how many blocks the volume has on each axis.
    pub blocks: UVec3,
    /// Is the level where the surface is, and where the fog starts.
    pub least: f32,
    /// Is how many bricks the textures have on each axis.
    pub bricks: UVec3,
    /// Is the level that gets the first color.
    pub cold: f32,
    /// Points to the sun.
    pub sun: Vec3,
    /// Is the level that gets the last color.
    pub hot: f32,
    /// Is how much light a meter of the hottest fog holds back.
    pub fog: f32,
    /// Counts the frames of the same picture, which only the render world knows.
    pub frame: u32,
    /// Is how far beside the middle of a pixel this frame looks, which only the render world knows.
    pub aside: Vec2,
    /// Is the length of a step through fog in voxels.
    pub step: f32,
    /// Is the time for a cubic meter at the level 0, and how often it doubles until the level 1.
    pub scale: Vec2,
    /// Is how far the fog goes on in the ground in meters, because time is counted at the feet.
    pub deep: f32,
    /// Is the exposure, the brightness and the saturation of the map.
    pub film: Vec3,
    /// Is how much this frame counts in the picture of the map, which only the render world knows.
    pub share: f32,
}

/// Has what both looks need for each frame.
#[derive(Debug, Resource)]
pub(super) struct Pass {
    layout: BindGroupLayoutDescriptor,
    /// Is for the picture from the pass before.
    before_layout: BindGroupLayoutDescriptor,
    /// Is for the finished pictures of voxels and map with their depths.
    finished_layout: BindGroupLayoutDescriptor,
    surface: CachedRenderPipelineId,
    /// Draws fog for every fourth pixel in both directions.
    fog_of_4: CachedRenderPipelineId,
    /// Are for every second pixel, first by blending and then with rays.
    fog_of_2: [CachedRenderPipelineId; 2],
    /// Are for all pixels, in the same way.
    fog: [CachedRenderPipelineId; 2],
    /// Adds a frame to the picture of the map.
    blend_map: CachedRenderPipelineId,
    show_surface: CachedRenderPipelineId,
    show_fog: CachedRenderPipelineId,
    /// Draws columns, and shows them.
    flat: [CachedRenderPipelineId; 2],
    sampler: Sampler,
    viridis: TextureView,
    /// Are used instead of a map where there is none.
    no_map: [TextureView; 2],
    no_sky: TextureView,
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
    let [layout, before_layout, finished_layout] = create_layouts();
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
            pipeline("blend_of_2", after(&before_layout), average, any.clone()),
            pipeline("fog", alone(), average, unfilled),
        ],
        show_surface: pipeline("show_surface", after(&finished_layout), over, nearest),
        blend_map: pipeline("blend_map", after(&before_layout), None, any.clone()),
        show_fog: pipeline("show_fog", after(&finished_layout), over, any),
        flat: [
            pipeline("flat", alone(), average, None),
            pipeline("show_flat", after(&finished_layout), over, None),
        ],
        layout,
        before_layout,
        finished_layout,
        sampler: device.create_sampler(&SamplerDescriptor {
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            ..default()
        }),
        viridis: create_viridis(&device, &queue),
        no_map: [TextureFormat::Rgba16Float, CORE_3D_DEPTH_FORMAT]
            .map(|format| create_empty(&device, format, TextureViewDimension::D2)),
        no_sky: create_empty(
            &device,
            TextureFormat::Rgba16Float,
            TextureViewDimension::Cube,
        ),
    });
}

/// Returns what a pass needs: the voxels, a picture, and all that is finished.
fn create_layouts() -> [BindGroupLayoutDescriptor; 3] {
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
                texture_2d(TextureSampleType::Float { filterable: false }),
                texture_depth_2d(),
                texture_cube(filterable),
            ),
        ),
    );
    let picture = texture_2d(TextureSampleType::Float { filterable: false });
    let before_layout = BindGroupLayoutDescriptor::new(
        "picture before",
        &BindGroupLayoutEntries::single(ShaderStages::FRAGMENT, picture),
    );
    let finished_layout = BindGroupLayoutDescriptor::new(
        "finished pictures",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::FRAGMENT,
            (picture, texture_depth_2d(), picture, texture_depth_2d()),
        ),
    );
    [layout, before_layout, finished_layout]
}

/// Creates a texture with a single pixel on each side, which stands for nothing.
fn create_empty(
    device: &RenderDevice,
    format: TextureFormat,
    dimension: TextureViewDimension,
) -> TextureView {
    // The graphics card fills new textures with zeros.
    let texture = device.create_texture(&TextureDescriptor {
        label: Some("nothing"),
        size: Extent3d {
            depth_or_array_layers: match dimension {
                TextureViewDimension::Cube => 6,
                _ => 1,
            },
            ..default()
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format,
        usage: TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    texture.create_view(&TextureViewDescriptor {
        dimension: Some(dimension),
        ..default()
    })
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

/// Are the pipelines that a look needs.
struct Pipelines<'a> {
    /// Is the first one of the layer.
    alone: &'a RenderPipeline,
    fog_of_2: [&'a RenderPipeline; 2],
    fog: [&'a RenderPipeline; 2],
    blend_map: &'a RenderPipeline,
    show: &'a RenderPipeline,
}

impl Pass {
    /// Returns the pipelines for a look, or nothing while some are not ready.
    fn find<'a>(&self, cache: &'a PipelineCache, look: Look) -> Option<Pipelines<'a>> {
        let find = |pipeline| cache.get_render_pipeline(pipeline);
        let (alone, show) = match look {
            Look::Surface => (self.surface, self.show_surface),
            Look::Fog => (self.fog_of_4, self.show_fog),
            Look::Flat => (self.flat[0], self.flat[1]),
        };
        Some(Pipelines {
            alone: find(alone)?,
            fog_of_2: [find(self.fog_of_2[0])?, find(self.fog_of_2[1])?],
            fog: [find(self.fog[0])?, find(self.fog[1])?],
            blend_map: find(self.blend_map)?,
            show: find(show)?,
        })
    }

    /// Returns the pictures of voxels and map for the last pass.
    fn finish(&self, device: &RenderDevice, cache: &PipelineCache, layer: &Layer) -> BindGroup {
        let [map, map_depth] = match layer.has_map() {
            true => [layer.maps()[0], &layer.map_depth],
            // An old picture may still be there.
            false => self.no_map.each_ref(),
        };
        device.create_bind_group(
            "finished pictures",
            &cache.get_bind_group_layout(&self.finished_layout),
            &BindGroupEntries::sequential((&layer.color, &layer.depth, map, map_depth)),
        )
    }
}

/// Is one pass that fills a picture.
struct Stroke<'a> {
    /// Is the name under which its time can be found.
    name: &'static str,
    /// Are used one after the other, and each fills the picture.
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

/// Draws the fog of a layer for more and more pixels.
///
/// These are every fourth one in both directions, then every second one, and then all.
/// `before` has the pictures of the first two passes, and `last` is the third one without its fog.
fn draw_fog(
    context: &mut RenderContext,
    group: (&BindGroup, [u32; 2]),
    layer: &Layer,
    pipelines: &Pipelines,
    before: [&BindGroup; 2],
    last: Stroke,
) {
    let size = half(layer.pixels());
    let first = Stroke {
        name: "coarse",
        pipelines: &[pipelines.alone],
        before: None,
        onto: onto(&layer.coarse[1], true),
        depth: None,
        size: half(size),
        share: 1.0,
    };
    paint(context, group, first);
    let second = Stroke {
        name: "coarse",
        pipelines: &pipelines.fog_of_2,
        before: Some(before[0]),
        onto: onto(&layer.coarse[0], true),
        depth: Some(cleared(&layer.coarse_depth, 1.0)),
        size,
        share: 1.0,
    };
    paint(context, group, second);
    let third = Stroke {
        pipelines: &pipelines.fog,
        before: Some(before[1]),
        depth: Some(cleared(&layer.filled, 1.0)),
        ..last
    };
    paint(context, group, third);
}

/// Adds a frame to the picture of the voxels.
fn draw_layer(
    context: &mut RenderContext,
    group: (&BindGroup, [u32; 2]),
    layer: &Layer,
    pipelines: &Pipelines,
    before: [&BindGroup; 2],
    look: Look,
) {
    let stroke = Stroke {
        name: "layer",
        pipelines: &[pipelines.alone],
        before: None,
        onto: onto(&layer.color, layer.frames == 0),
        depth: (look == Look::Surface).then(|| cleared(&layer.depth, 0.0)),
        size: layer.pixels(),
        // The first frame only shows the voxels at once, so the second one replaces it.
        share: 1.0 / layer.frames.max(1) as f32,
    };
    match look {
        Look::Fog => draw_fog(context, group, layer, pipelines, before, stroke),
        Look::Surface | Look::Flat => paint(context, group, stroke),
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
        &Look,
        &Rest,
        &mut Layer,
        Option<&Backdrop>,
    )>,
    // The camera of a map is only extracted when it draws.
    maps: Query<
        (&MainEntity, &ViewTarget, &ViewPrepassTextures),
        (With<MapView>, With<ExtractedCamera>),
    >,
    pass: Option<Res<Pass>>,
    textures: Option<Res<Textures>>,
    cache: Res<PipelineCache>,
    views: Res<ViewUniforms>,
    rays: Res<ComponentUniforms<Rays>>,
    images: Res<RenderAssets<GpuImage>>,
    mut context: RenderContext,
) {
    let (Some(pass), Some(textures)) = (pass, textures) else {
        return;
    };
    let (target, depth, prepass, view, index, look, rest, mut layer, backdrop) = view.into_inner();
    let Some(pipelines) = pass.find(&cache, *look) else {
        rest.tell(0);
        return;
    };
    let device = context.render_device();
    let map = backdrop.and_then(|backdrop| {
        let (_, target, depth) = maps.iter().find(|(map, ..)| map.id() == backdrop.camera)?;
        // It has no water, so that whoever is in the water can be seen.
        Some([target.main_texture_view(), depth.depth_only_view()?])
    });
    let map = map.filter(|_| layer.has_map());
    let has_new_map = map.is_some();
    let [map, map_depth] = map.unwrap_or(pass.no_map.each_ref());
    let sky = layer.sky().and_then(|sky| images.get(sky));
    let sky = sky.map_or(&pass.no_sky, |sky| &sky.texture_view);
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
                map,
                map_depth,
                sky,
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
    let last_map = before(layer.maps()[0]);
    let group = (&group, [view.offset, index.index()]);

    let size = layer.pixels();
    if has_new_map {
        let stroke = Stroke {
            name: "map",
            pipelines: &[pipelines.blend_map],
            before: Some(&last_map),
            onto: onto(layer.maps()[1], true),
            depth: Some(cleared(&layer.map_depth, 0.0)),
            size,
            share: 1.0,
        };
        paint(&mut context, group, stroke);
    }
    let is_drawn = has_new_map || !layer.has_map();
    // Without the picture of the map, this frame would have to be drawn again.
    if layer.frames <= rest.voxel_frames && is_drawn {
        let before = [&from_4, &from_2];
        draw_layer(&mut context, group, &layer, &pipelines, before, *look);
        layer.frames += 1;
    }
    if is_drawn {
        layer.go_on();
    }
    // Parts of the map are missing until all of its shaders are ready.
    if has_new_map && cache.waiting_pipelines().next().is_some() {
        layer.start_over();
    }
    rest.tell(layer.frames);

    let finished = pass.finish(context.render_device(), &cache, &layer);
    let stroke = Stroke {
        name: "voxels",
        pipelines: &[pipelines.show],
        before: Some(&finished),
        onto: target.get_color_attachment(),
        depth: (*look != Look::Flat).then(|| depth.get_attachment(StoreOp::Store)),
        size,
        share: 1.0,
    };
    paint(&mut context, group, stroke);
}
