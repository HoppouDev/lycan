//! Makes the picture that glass and water bend, with blurred copies of it for rough glass.
//!
//! Bevy only copies what is solid, and has no smaller copies.
//! This one also has the faces, but leaves out what is in front of the glass, as the game does.

use std::any::TypeId;

use bevy::asset::load_embedded_asset;
use bevy::core_pipeline::core_3d::Transparent3d;
use bevy::core_pipeline::prepass::ViewPrepassTextures;
use bevy::pbr::{RenderMaterialInstances, Transmissive3d, ViewTransmissionTexture};
use bevy::prelude::*;
use bevy::render::camera::ExtractedCamera;
use bevy::render::diagnostic::RecordDiagnostics;
use bevy::render::render_phase::{
    DrawFunctions, PhaseItem, SortedRenderPhase, TrackedRenderPass, ViewSortedRenderPhases,
};
use bevy::render::render_resource::binding_types::{
    sampler, texture_2d, texture_depth_2d, texture_storage_2d, uniform_buffer,
};
use bevy::render::render_resource::{
    BindGroup, BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries,
    CachedComputePipelineId, ComputePassDescriptor, ComputePipelineDescriptor, Extent3d,
    FilterMode, MipmapFilterMode, PipelineCache, RenderPassDescriptor, Sampler, SamplerBindingType,
    SamplerDescriptor, ShaderStages, ShaderType, StorageTextureAccess, StoreOp, Texture,
    TextureAspect, TextureDescriptor, TextureDimension, TextureFormat, TextureSampleType,
    TextureUsages, TextureView, TextureViewDescriptor, UniformBuffer,
};
use bevy::render::renderer::{RenderContext, RenderDevice, RenderQueue, ViewQuery};
use bevy::render::view::{ExtractedView, ViewDepthStencilTexture, ViewTarget};

use super::camera::MapView;
use super::materials::face::Face;
use super::materials::glass::Glass;
use super::materials::surface::Surface;
use crate::stroke::{cleared, emptied, kept};

/// Is how many times smaller than the picture that with the depth of glass and water is.
const COARSER: u32 = 4;
/// Are how many pixels on each side a group of the shaders fills.
const MASKED: u32 = 8;
const SHRUNK: u32 = 16;

/// Is how many copies there are with the picture itself, as `glass.wesl` needs no blurrier ones.
const LEVELS: usize = 8;
/// Is how many smaller copies water needs, because the next frame reads the first one.
const WATER_LEVELS: usize = 1;

/// Has the pipelines and what they need.
#[derive(Debug, Resource)]
pub(crate) struct Pass {
    mask_layout: BindGroupLayoutDescriptor,
    shrink_layout: BindGroupLayoutDescriptor,
    mask: CachedComputePipelineId,
    shrink: CachedComputePipelineId,
    /// Also blends between the copies.
    sampler: Sampler,
}

/// Has the pictures for one camera, which are kept because each frame needs the last one.
#[derive(Component)]
pub(crate) struct Behind {
    size: UVec2,
    /// Has everything solid, and the faces.
    seen: Texture,
    seen_view: TextureView,
    /// Has the depth of the nearest glass or water, and colors that nobody needs.
    covers: TextureView,
    cover_colors: TextureView,
    /// Are the picture and all copies of it, each half as large as the one before.
    copies: Vec<TextureView>,
    /// Have what the shader needs for each copy but the first.
    shrunk: Vec<BindGroup>,
    all: TextureView,
    /// Says whether the pictures get filled in this frame, or else in the last one.
    is_filled: bool,
    clip_from_world: Mat4,
    before: UniformBuffer<Before>,
}

/// Says how to find something in the last frame.
#[derive(Clone, Copy, Debug, Default, ShaderType)]
struct Before {
    /// Leads from this frame to the last one.
    clip_from_clip: Mat4,
    /// Is 1 if there is no last frame, and else 0.
    is_new: u32,
}

/// Creates the pipelines.
pub(crate) fn prepare(
    mut commands: Commands,
    assets: Res<AssetServer>,
    cache: Res<PipelineCache>,
    device: Res<RenderDevice>,
) {
    let filterable = TextureSampleType::Float { filterable: true };
    let onto = || texture_storage_2d(TextureFormat::Rgba16Float, StorageTextureAccess::WriteOnly);
    let mask_layout = BindGroupLayoutDescriptor::new(
        "mask what is behind glass",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::COMPUTE,
            (
                uniform_buffer::<Before>(false),
                texture_2d(filterable),
                texture_depth_2d(),
                texture_depth_2d(),
                texture_2d(filterable),
                onto(),
            ),
        ),
    );
    let shrink_layout = BindGroupLayoutDescriptor::new(
        "blur what is behind glass",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::COMPUTE,
            (
                texture_2d(filterable),
                sampler(SamplerBindingType::Filtering),
                onto(),
            ),
        ),
    );
    let assets = assets.as_ref();
    let mask = cache.queue_compute_pipeline(ComputePipelineDescriptor {
        label: Some("mask what is behind glass".into()),
        layout: vec![mask_layout.clone()],
        shader: load_embedded_asset!(assets, "mask.wesl"),
        ..default()
    });
    let shrink = cache.queue_compute_pipeline(ComputePipelineDescriptor {
        label: Some("blur what is behind glass".into()),
        layout: vec![shrink_layout.clone()],
        shader: load_embedded_asset!(assets, "shrink.wesl"),
        ..default()
    });
    let sampler = device.create_sampler(&SamplerDescriptor {
        label: Some("what is behind glass"),
        mag_filter: FilterMode::Linear,
        min_filter: FilterMode::Linear,
        mipmap_filter: MipmapFilterMode::Linear,
        ..default()
    });
    commands.insert_resource(Pass {
        mask_layout,
        shrink_layout,
        mask,
        shrink,
        sampler,
    });
}

/// Lets glass and water read the picture from here instead of that from Bevy.
pub(crate) fn replace(
    mut views: Query<
        (
            Entity,
            &ExtractedCamera,
            &ExtractedView,
            &ViewDepthStencilTexture,
            Option<&mut ViewTransmissionTexture>,
            Option<&mut Behind>,
        ),
        With<MapView>,
    >,
    covers: Res<ViewSortedRenderPhases<Transmissive3d>>,
    (pass, cache): (Option<Res<Pass>>, Res<PipelineCache>),
    (device, queue): (Res<RenderDevice>, Res<RenderQueue>),
    mut commands: Commands,
) {
    let Some(pass) = pass else {
        return;
    };
    let is_ready = [pass.mask, pass.shrink]
        .iter()
        .all(|&pipeline| cache.get_compute_pipeline(pipeline).is_some());
    for (entity, camera, view, depth, mut picture, behind) in &mut views {
        let covers = covers.get(&view.retained_view_entity);
        let is_needed = is_ready && covers.is_some_and(|covers| !covers.items.is_empty());
        let size = camera.physical_target_size;
        let Some(size) = size.filter(|_| is_needed) else {
            if let Some(mut behind) = behind {
                behind.is_filled = false;
            }
            continue;
        };
        let clip_from_world = view.clip_from_view * view.world_from_view.to_matrix().inverse();
        let mut show = |behind: &mut Behind| {
            let clip_from_clip = behind.clip_from_world * clip_from_world.inverse();
            behind.before.set(Before {
                clip_from_clip,
                is_new: u32::from(!behind.is_filled),
            });
            behind.before.write_buffer(&device, &queue);
            behind.clip_from_world = clip_from_world;
            behind.is_filled = true;
            let new = ViewTransmissionTexture {
                texture: behind.seen.clone(),
                view: behind.all.clone(),
                sampler: pass.sampler.clone(),
            };
            match &mut picture {
                Some(picture) => **picture = new,
                None => drop(commands.entity(entity).insert(new)),
            }
        };
        match behind {
            Some(mut behind) if behind.size == size => show(&mut behind),
            _ => {
                let depths = depth.texture().format();
                let mut behind = Behind::new(&device, size, depths, view.target_format);
                let layout = cache.get_bind_group_layout(&pass.shrink_layout);
                let shrunk = behind.copies.windows(2).map(|pair| {
                    let entries = BindGroupEntries::sequential((&pair[0], &pass.sampler, &pair[1]));
                    device.create_bind_group("blur what is behind glass", &layout, &entries)
                });
                behind.shrunk = shrunk.collect();
                show(&mut behind);
                commands.entity(entity).insert(behind);
            }
        }
    }
}

impl Behind {
    /// Creates empty pictures of this size.
    fn new(
        device: &RenderDevice,
        size: UVec2,
        depths: TextureFormat,
        colors: TextureFormat,
    ) -> Self {
        let create = |label, size: UVec2, levels, format, usage| {
            device.create_texture(&TextureDescriptor {
                label: Some(label),
                size: Extent3d {
                    width: size.x,
                    height: size.y,
                    depth_or_array_layers: 1,
                },
                mip_level_count: levels,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let drawn = TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING;
        let filled = TextureUsages::STORAGE_BINDING | TextureUsages::TEXTURE_BINDING;
        let size = size.max(UVec2::ONE);
        let coarse = (size / COARSER).max(UVec2::ONE);
        let levels = (size.min_element().ilog2() + 1).min(LEVELS as u32);
        let seen = create("seen", size, 1, colors, drawn | TextureUsages::COPY_DST);
        let all = create("behind", size, levels, TextureFormat::Rgba16Float, filled);
        let copy = |level| {
            all.create_view(&TextureViewDescriptor {
                base_mip_level: level,
                mip_level_count: Some(1),
                ..default()
            })
        };
        Behind {
            size,
            seen_view: seen.create_view(&default()),
            seen,
            covers: create("covers", coarse, 1, depths, drawn).create_view(
                &TextureViewDescriptor {
                    aspect: TextureAspect::All,
                    ..default()
                },
            ),
            cover_colors: create("cover colors", coarse, 1, colors, drawn).create_view(&default()),
            copies: (0..levels).map(copy).collect(),
            shrunk: Vec::new(),
            all: all.create_view(&default()),
            is_filled: false,
            clip_from_world: Mat4::IDENTITY,
            before: UniformBuffer::from(Before::default()),
        }
    }
}

/// Fills the picture and its copies once everything solid is drawn.
pub(crate) fn fill(
    world: &World,
    view: ViewQuery<(
        &ExtractedView,
        &ViewTarget,
        &ViewDepthStencilTexture,
        &ViewPrepassTextures,
        &Behind,
    )>,
    covers: Res<ViewSortedRenderPhases<Transmissive3d>>,
    pass: Option<Res<Pass>>,
    cache: Res<PipelineCache>,
    mut context: RenderContext,
) {
    let entity = view.entity();
    let (view, target, depth, prepass, behind) = view.into_inner();
    let covers = covers.get(&view.retained_view_entity);
    let covers = covers.filter(|_| behind.is_filled);
    let (Some(covers), Some(pass), Some(depths)) = (covers, pass, prepass.depth_only_view()) else {
        return;
    };
    let (Some(mask), Some(shrink)) = (
        cache.get_compute_pipeline(pass.mask),
        cache.get_compute_pipeline(pass.shrink),
    ) else {
        return;
    };
    let recorder = context.diagnostic_recorder();
    let recorder = recorder.as_deref();

    // Their colors are wrong here, but only their depth counts.
    let mut drawing = context.begin_tracked_render_pass(RenderPassDescriptor {
        label: Some("cover"),
        color_attachments: &[Some(emptied(&behind.cover_colors))],
        depth_stencil_attachment: Some(cleared(&behind.covers, 0.0)),
        ..default()
    });
    let span = recorder.pass_span(&mut drawing, "cover");
    if let Err(e) = covers.render(&mut drawing, world, entity) {
        error!("can't draw the depth of glass and water: {e:?}");
    }
    span.end(&mut drawing);
    drop(drawing);

    context.command_encoder().copy_texture_to_texture(
        target.main_texture().as_image_copy(),
        behind.seen.as_image_copy(),
        behind.seen.size(),
    );
    let mut drawing = context.begin_tracked_render_pass(RenderPassDescriptor {
        label: Some("faces behind glass"),
        color_attachments: &[Some(kept(&behind.seen_view))],
        depth_stencil_attachment: Some(depth.get_attachment(StoreOp::Store)),
        ..default()
    });
    let span = recorder.pass_span(&mut drawing, "faces behind glass");
    draw_faces(world, entity, view, &mut drawing);
    span.end(&mut drawing);
    drop(drawing);

    let masked = context.render_device().create_bind_group(
        "mask what is behind glass",
        &cache.get_bind_group_layout(&pass.mask_layout),
        &BindGroupEntries::sequential((
            &behind.before,
            &behind.seen_view,
            depths,
            &behind.covers,
            &behind.copies[1.min(behind.copies.len() - 1)],
            &behind.copies[0],
        )),
    );
    let mut filling = context
        .command_encoder()
        .begin_compute_pass(&ComputePassDescriptor {
            label: Some("blur behind glass"),
            timestamp_writes: None,
        });
    let span = recorder.pass_span(&mut filling, "blur behind glass");
    filling.set_pipeline(mask);
    filling.set_bind_group(0, &masked, &[]);
    let groups = behind.size.map(|side| side.div_ceil(MASKED));
    filling.dispatch_workgroups(groups.x, groups.y, 1);
    filling.set_pipeline(shrink);
    let has_glass = has_glass(covers, world.resource::<RenderMaterialInstances>());
    let levels = if has_glass { LEVELS } else { WATER_LEVELS };
    for (level, group) in (1..).zip(&behind.shrunk).take(levels) {
        filling.set_bind_group(0, group, &[]);
        let size = behind.size.map(|side| (side >> level).max(1));
        let groups = size.map(|side| side.div_ceil(SHRUNK));
        filling.dispatch_workgroups(groups.x, groups.y, 1);
    }
    span.end(&mut filling);
}

/// Returns whether there is any glass and not only water.
fn has_glass(
    covers: &SortedRenderPhase<Transmissive3d>,
    materials: &RenderMaterialInstances,
) -> bool {
    covers.items.values().any(|cover| {
        let material = materials.instances.get(&cover.main_entity());
        material.is_some_and(|material| material.asset_id.type_id() == TypeId::of::<Glass>())
    })
}

/// Draws all faces, and the lenses before them.
///
/// Drops, clouds and splashes stay away, because the glass would smear those in front of it.
fn draw_faces<'w>(
    world: &'w World,
    entity: Entity,
    view: &ExtractedView,
    drawing: &mut TrackedRenderPass<'w>,
) {
    let phases = world.resource::<ViewSortedRenderPhases<Transparent3d>>();
    let Some(phase) = phases.get(&view.retained_view_entity) else {
        return;
    };
    let materials = world.resource::<RenderMaterialInstances>();
    let is_worn = |item: &Transparent3d| {
        let material = materials.instances.get(&item.main_entity());
        let kind = material.map(|material| material.asset_id.type_id());
        kind == Some(TypeId::of::<Face>()) || kind == Some(TypeId::of::<Surface>())
    };
    let functions = world.resource::<DrawFunctions<Transparent3d>>();
    let mut functions = functions.write();
    functions.prepare(world);
    let mut rest = 0;
    for item in phase.items.values() {
        // The first item of a batch draws all others in it.
        if rest > 0 {
            rest -= 1;
            continue;
        }
        rest = item.batch_range().len().saturating_sub(1);
        if item.batch_range().is_empty() || !is_worn(item) {
            continue;
        }
        if let Some(function) = functions.get_mut(item.draw_function())
            && let Err(e) = function.draw(world, drawing, entity, item)
        {
            error!("can't draw a face behind glass: {e:?}");
        }
    }
}
