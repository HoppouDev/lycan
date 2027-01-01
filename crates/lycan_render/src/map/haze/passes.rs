//! Has the passes that fill the picture of the haze and show it.

use std::num::NonZeroU32;

use bevy::asset::load_embedded_asset;
use bevy::core_pipeline::FullscreenShader;
use bevy::core_pipeline::prepass::ViewPrepassTextures;
use bevy::ecs::system::SystemParam;
use bevy::math::Mat3A;
use bevy::pbr::{
    LightMeta, LightProbesBuffer, LightProbesUniform, MAX_VIEW_LIGHT_PROBES, MeshPipeline,
    RenderViewLightProbes, ShadowSamplers, ViewLightProbesUniformOffset, ViewLightsUniformOffset,
    ViewShadowBindings,
};
use bevy::prelude::*;
use bevy::render::camera::ExtractedCamera;
use bevy::render::diagnostic::RecordDiagnostics;
use bevy::render::extract_component::{ComponentUniforms, DynamicUniformIndex};
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::binding_types::{
    sampler, texture_2d_array, texture_3d, texture_cube, texture_depth_2d, texture_storage_3d,
    uniform_buffer, uniform_buffer_sized,
};
use bevy::render::render_resource::{
    BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, BlendComponent,
    CachedComputePipelineId, CachedRenderPipelineId, ColorTargetState, ColorWrites,
    ComputePassDescriptor, ComputePipelineDescriptor, FragmentState, PipelineCache,
    RenderPipelineDescriptor, SamplerBindingType, ShaderStages, StorageTextureAccess,
    TextureFormat, TextureSampleType, TextureViewId,
};
use bevy::render::renderer::{RenderContext, ViewQuery};
use bevy::render::texture::GpuImage;
use bevy::render::view::{ExtractedView, ViewTarget, ViewUniform, ViewUniformOffset, ViewUniforms};

use super::{HAZE, Haze, SIZE};
use crate::map::camera::MapView;
use crate::map::materials::see_through;
use crate::map::probes::BLACK;
use crate::stroke::{Stroke, kept, paint};

/// Is how many places on each side a group of the shader fills.
const GROUP: u32 = 8;
/// Is how many pictures of the surroundings a shader gets.
const PROBES: NonZeroU32 = NonZeroU32::new(MAX_VIEW_LIGHT_PROBES as u32).unwrap();

/// Has the pipelines and what they need.
#[derive(Debug, Resource)]
pub(crate) struct Pass {
    /// Has the camera, the sun and its shadows, with the numbers that Bevy gives them.
    lit_layout: BindGroupLayoutDescriptor,
    /// Has the pictures of the surroundings, also with the numbers of Bevy.
    around_layout: BindGroupLayoutDescriptor,
    /// Says whether a shader can have several pictures in one place, without which it gets none.
    has_around: bool,
    fill_layout: BindGroupLayoutDescriptor,
    show_layout: BindGroupLayoutDescriptor,
    fill: CachedComputePipelineId,
    show: CachedRenderPipelineId,
}

/// Creates the pipelines.
pub(crate) fn prepare(
    mut commands: Commands,
    assets: Res<AssetServer>,
    fullscreen: Res<FullscreenShader>,
    cache: Res<PipelineCache>,
    meshes: Res<MeshPipeline>,
) {
    let assets = assets.as_ref();
    let has_around = meshes.binding_arrays_are_usable;
    let [lit_layout, around_layout, fill_layout, show_layout] = create_layouts(has_around);
    let defs: &[&str] = match has_around {
        true => &["ENVIRONMENT_MAP", "MULTIPLE_LIGHT_PROBES_IN_ARRAY"],
        false => &[],
    };
    let fill = cache.queue_compute_pipeline(ComputePipelineDescriptor {
        label: Some("fill haze".into()),
        layout: vec![
            lit_layout.clone(),
            around_layout.clone(),
            fill_layout.clone(),
        ],
        shader: load_embedded_asset!(assets, "fill.wesl"),
        shader_defs: defs.iter().map(|&def| def.into()).collect(),
        ..default()
    });
    let show = cache.queue_render_pipeline(RenderPipelineDescriptor {
        label: Some("show haze".into()),
        layout: vec![show_layout.clone()],
        vertex: fullscreen.to_vertex_state(),
        fragment: Some(FragmentState {
            shader: load_embedded_asset!(assets, "show.wesl"),
            targets: vec![Some(ColorTargetState {
                format: TextureFormat::Rgba16Float,
                blend: Some(see_through(BlendComponent::OVER)),
                write_mask: ColorWrites::ALL,
            })],
            ..default()
        }),
        ..default()
    });
    commands.insert_resource(Pass {
        lit_layout,
        around_layout,
        has_around,
        fill_layout,
        show_layout,
        fill,
        show,
    });
}

/// Returns what both passes need: the light, the surroundings, the picture to fill, and everything to show it.
fn create_layouts(has_around: bool) -> [BindGroupLayoutDescriptor; 4] {
    let filterable = TextureSampleType::Float { filterable: true };
    let filtering = SamplerBindingType::Filtering;
    let lit = BindGroupLayoutEntries::with_indices(
        ShaderStages::COMPUTE,
        (
            (0, uniform_buffer::<ViewUniform>(true)),
            (1, uniform_buffer_sized(true, None)),
            (5, texture_2d_array(TextureSampleType::Depth)),
            (6, sampler(SamplerBindingType::Comparison)),
            (12, uniform_buffer::<LightProbesUniform>(true)),
        ),
    );
    let around = BindGroupLayoutEntries::with_indices(
        ShaderStages::COMPUTE,
        (
            (1, texture_cube(filterable).count(PROBES)),
            (2, sampler(filtering)),
        ),
    );
    let around: &[_] = if has_around { &around } else { &[] };
    let fill = BindGroupLayoutEntries::sequential(
        ShaderStages::COMPUTE,
        (
            uniform_buffer::<Haze>(true),
            texture_cube(filterable),
            sampler(filtering),
            texture_storage_3d(TextureFormat::Rgba16Float, StorageTextureAccess::WriteOnly),
        ),
    );
    let show = BindGroupLayoutEntries::sequential(
        ShaderStages::FRAGMENT,
        (
            uniform_buffer::<ViewUniform>(true),
            uniform_buffer::<Haze>(true),
            texture_cube(filterable),
            sampler(filtering),
            texture_3d(filterable),
            texture_depth_2d(),
        ),
    );
    [
        BindGroupLayoutDescriptor::new("lit haze", &lit),
        BindGroupLayoutDescriptor::new("surroundings of haze", around),
        BindGroupLayoutDescriptor::new("fill haze", &fill),
        BindGroupLayoutDescriptor::new("show haze", &show),
    ]
}

/// Has what both passes read.
#[derive(SystemParam)]
pub(crate) struct Sources<'w> {
    pass: Option<Res<'w, Pass>>,
    cache: Res<'w, PipelineCache>,
    views: Res<'w, ViewUniforms>,
    hazes: Res<'w, ComponentUniforms<Haze>>,
    images: Res<'w, RenderAssets<GpuImage>>,
}

impl Sources<'_> {
    /// Returns the picture of the haze and the sky, which is black for a map without one.
    fn pictures(&self, map: &MapView) -> Option<[&GpuImage; 2]> {
        let sky = map.sky.and_then(|sky| self.images.get(sky));
        let sky = sky.or_else(|| self.images.get(&BLACK));
        self.images.get(&HAZE).zip(sky).map(<[_; 2]>::from)
    }
}

/// Is everything that the picture of the haze shows while there is no mist.
#[derive(Debug, PartialEq)]
pub(crate) struct Filled {
    haze: Haze,
    clip: Mat4,
    /// Is how the camera is turned, because haze without mist is the same from everywhere.
    turn: Mat3A,
    to_sun: Vec3,
    pictures: [TextureViewId; 2],
}

/// Fills the picture of the haze for a camera of the map, unless it has that already.
pub(crate) fn fill(
    view: ViewQuery<(
        &MapView,
        &ViewUniformOffset,
        &ViewLightsUniformOffset,
        &ViewShadowBindings,
        (
            &ViewLightProbesUniformOffset,
            &RenderViewLightProbes<EnvironmentMapLight>,
        ),
        (&DynamicUniformIndex<Haze>, &Haze, &ExtractedView),
    )>,
    sources: Sources,
    (lights, probes): (Res<LightMeta>, Res<LightProbesBuffer>),
    samplers: Res<ShadowSamplers>,
    mut last: Local<Option<Filled>>,
    mut context: RenderContext,
) {
    let (map, view, light, shadows, (probe, around), (index, air, eye)) = view.into_inner();
    let cache = &sources.cache;
    let (Some(pass), Some([haze, sky])) = (&sources.pass, sources.pictures(map)) else {
        return;
    };
    let (Some(pipeline), Some(views), Some(lights), Some(probes), Some(hazes), Some(black)) = (
        cache.get_compute_pipeline(pass.fill),
        sources.views.uniforms.binding(),
        lights.view_gpu_lights.binding(),
        probes.binding(),
        sources.hazes.uniforms().binding(),
        sources.images.get(&BLACK),
    ) else {
        return;
    };
    // Mist has shafts of light, which change with everything that moves.
    let filled = air.is_clear().then(|| Filled {
        haze: *air,
        clip: eye.clip_from_view,
        turn: eye.world_from_view.affine().matrix3,
        to_sun: map.sun,
        pictures: [haze, sky].map(|picture| picture.texture_view.id()),
    });
    if filled.is_some() && *last == filled {
        return;
    }
    *last = filled;
    let device = context.render_device();
    let lit = device.create_bind_group(
        "lit haze",
        &cache.get_bind_group_layout(&pass.lit_layout),
        &BindGroupEntries::with_indices((
            (0, views),
            (1, lights),
            (5, &shadows.directional_light_depth_texture_view),
            (6, &samplers.directional_light_comparison_sampler),
            (12, probes),
        )),
    );
    let mut pictures: Vec<_> = around
        .binding_index_to_textures
        .iter()
        .map(|ids| {
            &*sources
                .images
                .get(ids.specular)
                .unwrap_or(black)
                .texture_view
        })
        .collect();
    // The shader needs all of them, also those that no probe has.
    pictures.resize(MAX_VIEW_LIGHT_PROBES, &*black.texture_view);
    let around = BindGroupEntries::with_indices(((1, &pictures[..]), (2, &haze.sampler)));
    let around = device.create_bind_group(
        "surroundings of haze",
        &cache.get_bind_group_layout(&pass.around_layout),
        if pass.has_around { &around } else { &[] },
    );
    let own = device.create_bind_group(
        "fill haze",
        &cache.get_bind_group_layout(&pass.fill_layout),
        &BindGroupEntries::sequential((
            hazes,
            &sky.texture_view,
            &haze.sampler,
            &haze.texture_view,
        )),
    );
    let recorder = context.diagnostic_recorder();
    let recorder = recorder.as_deref();
    let mut filling = context
        .command_encoder()
        .begin_compute_pass(&ComputePassDescriptor {
            label: Some("fill haze"),
            timestamp_writes: None,
        });
    let span = recorder.pass_span(&mut filling, "fill haze");
    filling.set_pipeline(pipeline);
    filling.set_bind_group(0, &lit, &[view.offset, light.offset, **probe]);
    filling.set_bind_group(1, &around, &[]);
    filling.set_bind_group(2, &own, &[index.index()]);
    let [columns, rows] = [SIZE.width, SIZE.height].map(|side| side.div_ceil(GROUP));
    filling.dispatch_workgroups(columns, rows, 1);
    span.end(&mut filling);
}

/// Puts haze over everything that a camera of the map has drawn so far, and the sky behind it.
pub(crate) fn show(
    view: ViewQuery<(
        &MapView,
        &ExtractedCamera,
        &ViewTarget,
        &ViewPrepassTextures,
        &ViewUniformOffset,
        &DynamicUniformIndex<Haze>,
    )>,
    sources: Sources,
    mut context: RenderContext,
) {
    let (map, camera, target, prepass, view, index) = view.into_inner();
    let cache = &sources.cache;
    let (Some(pass), Some([haze, sky])) = (&sources.pass, sources.pictures(map)) else {
        return;
    };
    let (Some(pipeline), Some(views), Some(hazes), Some(depths), Some(size)) = (
        cache.get_render_pipeline(pass.show),
        sources.views.uniforms.binding(),
        sources.hazes.uniforms().binding(),
        prepass.depth_only_view(),
        camera.physical_target_size,
    ) else {
        return;
    };
    let group = context.render_device().create_bind_group(
        "show haze",
        &cache.get_bind_group_layout(&pass.show_layout),
        &BindGroupEntries::sequential((
            views,
            hazes,
            &sky.texture_view,
            &haze.sampler,
            &haze.texture_view,
            depths,
        )),
    );
    let stroke = Stroke {
        name: "show haze",
        pipelines: &[pipeline],
        before: None,
        onto: kept(target.main_texture_view()),
        depth: None,
        size,
    };
    paint(
        &mut context,
        (&group, &[view.offset, index.index()]),
        stroke,
    );
}
