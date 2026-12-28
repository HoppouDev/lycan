//! Creates everything that the passes share.

use bevy::asset::load_embedded_asset;
use bevy::core_pipeline::FullscreenShader;
use bevy::core_pipeline::core_3d::CORE_3D_DEPTH_FORMAT;
use bevy::image::ToExtents;
use bevy::prelude::*;
use bevy::render::render_resource::binding_types::{
    sampler, storage_buffer_read_only_sized, texture_2d, texture_3d, texture_cube,
    texture_depth_2d, uniform_buffer,
};
use bevy::render::render_resource::{
    BindGroup, BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, BlendComponent,
    BlendFactor, BlendOperation, BlendState, CachedRenderPipelineId, ColorTargetState, ColorWrites,
    CompareFunction, DepthBiasState, DepthStencilState, Extent3d, FilterMode, FragmentState,
    PipelineCache, RenderPipeline, RenderPipelineDescriptor, Sampler, SamplerBindingType,
    SamplerDescriptor, ShaderStages, StencilState, TextureDataOrder, TextureDescriptor,
    TextureDimension, TextureFormat, TextureSampleType, TextureUsages, TextureView,
    TextureViewDescriptor, TextureViewDimension,
};
use bevy::render::renderer::{RenderDevice, RenderQueue};
use bevy::render::view::ViewUniform;
use bevy::shader::Shader;

use super::rays::{Look, Rays};
use crate::colors;
use crate::layer::Layer;

/// Is how many colors the shader blends between.
const COLORS: u32 = 256;

/// Has what both looks need for each frame.
#[derive(Debug, Resource)]
pub(crate) struct Pass {
    pub(super) layout: BindGroupLayoutDescriptor,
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
    pub(super) sampler: Sampler,
    pub(super) viridis: TextureView,
    /// Are used instead of a map where there is none.
    pub(super) no_map: [TextureView; 2],
    pub(super) no_sky: TextureView,
}

/// Queues pipelines that fill a picture.
struct Maker<'a> {
    cache: &'a PipelineCache,
    fullscreen: &'a FullscreenShader,
    /// Has what every pass needs, which is the first group.
    layout: &'a BindGroupLayoutDescriptor,
}

impl Maker<'_> {
    /// Queues a pipeline for an entry point of a shader.
    ///
    /// `before` is the layout of a second group, for a pass that needs pictures of earlier ones.
    fn queue(
        &self,
        shader: &Handle<Shader>,
        entry: &'static str,
        before: Option<&BindGroupLayoutDescriptor>,
        blend: Option<BlendState>,
        depth_stencil: Option<DepthStencilState>,
    ) -> CachedRenderPipelineId {
        let layouts = [Some(self.layout), before];
        self.cache.queue_render_pipeline(RenderPipelineDescriptor {
            label: Some(entry.into()),
            layout: layouts.into_iter().flatten().cloned().collect(),
            vertex: self.fullscreen.to_vertex_state(),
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
    }
}

/// Blends a frame into an average, where the constant of the pass is its share.
fn averaged() -> BlendState {
    let share = BlendComponent {
        src_factor: BlendFactor::Constant,
        dst_factor: BlendFactor::OneMinusConstant,
        operation: BlendOperation::Add,
    };
    BlendState {
        color: share,
        alpha: share,
    }
}

/// Lets a pass write its depth where the one that is there compares like this.
fn depth(compare: CompareFunction) -> DepthStencilState {
    DepthStencilState {
        format: CORE_3D_DEPTH_FORMAT,
        depth_write_enabled: Some(true),
        depth_compare: Some(compare),
        stencil: StencilState::default(),
        bias: DepthBiasState::default(),
    }
}

/// Creates the pipelines.
pub(crate) fn prepare(
    mut commands: Commands,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    assets: Res<AssetServer>,
    fullscreen: Res<FullscreenShader>,
    cache: Res<PipelineCache>,
) {
    let [layout, before_layout, finished_layout] = create_layouts();
    let assets = assets.as_ref();
    let surface = load_embedded_asset!(assets, "surface.wesl");
    let fog = load_embedded_asset!(assets, "fog.wesl");
    let flat = load_embedded_asset!(assets, "flat.wesl");
    let map = load_embedded_asset!(assets, "map.wesl");
    let maker = Maker {
        cache: &cache,
        fullscreen: &fullscreen,
        layout: &layout,
    };
    // Every frame counts for the average, whatever is in front.
    let any = Some(depth(CompareFunction::Always));
    let nearest = Some(depth(CompareFunction::GreaterEqual));
    // Passes are at a depth of 0, so those that fill pixels keep later ones away from them.
    let unfilled = Some(DepthStencilState {
        depth_write_enabled: Some(false),
        ..depth(CompareFunction::Less)
    });
    let average = Some(averaged());
    let over = Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING);
    let (before, finished) = (Some(&before_layout), Some(&finished_layout));
    commands.insert_resource(Pass {
        surface: maker.queue(&surface, "surface", None, average, any.clone()),
        fog_of_4: maker.queue(&fog, "fog_of_4", None, None, None),
        fog_of_2: [
            maker.queue(&fog, "blend_of_4", before, None, any.clone()),
            maker.queue(&fog, "fog_of_2", None, None, unfilled.clone()),
        ],
        fog: [
            maker.queue(&fog, "blend_of_2", before, average, any.clone()),
            maker.queue(&fog, "fog", None, average, unfilled),
        ],
        show_surface: maker.queue(&surface, "show_surface", finished, over, nearest),
        blend_map: maker.queue(&map, "blend_map", before, None, any.clone()),
        show_fog: maker.queue(&fog, "show_fog", finished, over, any),
        flat: [
            maker.queue(&flat, "flat", None, average, None),
            maker.queue(&flat, "show_flat", finished, over, None),
        ],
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
        layout,
        before_layout,
        finished_layout,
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
pub(super) struct Pipelines<'a> {
    /// Is the first one of the layer.
    pub(super) alone: &'a RenderPipeline,
    pub(super) fog_of_2: [&'a RenderPipeline; 2],
    pub(super) fog: [&'a RenderPipeline; 2],
    pub(super) blend_map: &'a RenderPipeline,
    pub(super) show: &'a RenderPipeline,
}

impl Pass {
    /// Returns the pipelines for a look, or nothing while some are not ready.
    pub(super) fn find<'a>(&self, cache: &'a PipelineCache, look: Look) -> Option<Pipelines<'a>> {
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

    /// Binds the picture from the pass before.
    pub(super) fn bind_before(
        &self,
        device: &RenderDevice,
        cache: &PipelineCache,
        picture: &TextureView,
    ) -> BindGroup {
        device.create_bind_group(
            "picture before",
            &cache.get_bind_group_layout(&self.before_layout),
            &BindGroupEntries::single(picture),
        )
    }

    /// Binds the pictures of voxels and map for the last pass.
    pub(super) fn finish(
        &self,
        device: &RenderDevice,
        cache: &PipelineCache,
        layer: &Layer,
    ) -> BindGroup {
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
