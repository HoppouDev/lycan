//! Finds shadows of what is too thin or too close for the shadows of the sun, before anything is drawn.
//!
//! Each pixel has to look at 60 others, so groups of pixels that lie on the same ray share what they read.

use bevy::asset::{RenderAssetUsages, load_embedded_asset, uuid_handle};
use bevy::camera::RenderTarget;
use bevy::core_pipeline::prepass::ViewPrepassTextures;
use bevy::image::ToExtents;
use bevy::light::ShadowFilteringMethod;
use bevy::prelude::*;
use bevy::render::diagnostic::RecordDiagnostics;
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::binding_types::{
    storage_buffer_read_only, texture_depth_2d, texture_storage_2d, uniform_buffer,
};
use bevy::render::render_resource::{
    BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, CachedComputePipelineId,
    ComputePassDescriptor, ComputePipelineDescriptor, PipelineCache, ShaderStages, ShaderType,
    StorageBuffer, StorageTextureAccess, TextureDimension, TextureFormat, TextureUsages,
    UniformBuffer,
};
use bevy::render::renderer::{RenderContext, RenderQueue, ViewQuery};
use bevy::render::texture::GpuImage;
use bevy::render::view::ExtractedView;
use lycan_recording::METERS;

use super::camera::MapView;
use super::land::Stock;

/// Is the picture of these shadows, which has 1 where all light of the sun arrives.
pub(super) const CONTACT: Handle<Image> = uuid_handle!("5b7f3c1e-84a2-4d0b-9a41-c0e6f2d7a918");
/// Is the step in which that picture grows, because all materials need it again then.
const ROOM: u32 = 256;
/// Is how many pixels a group of the shader follows along a ray.
const LONG: u32 = 64;
/// Is how many groups are in a row, because there can be more than fit into a single one.
const ROW: u32 = 1024;
/// Is how far behind its front something still throws a shadow, in meters.
const THICKNESS: f32 = 2.0 * METERS;
/// Are how large a pixel is where these shadows begin to vanish, and where none are left, in meters.
const FADE: Vec2 = Vec2::new(0.75 * METERS, 1.5 * METERS);

/// Says how the light of the sun goes through a picture, with the same fields as in the shader.
#[derive(Clone, Copy, Debug, Default, ShaderType)]
struct Sun {
    /// Is where the sun is in the picture, in pixels.
    middle: Vec2,
    /// Is 1 if it is ahead of the camera, and -1 if its light goes there.
    side: f32,
    /// Is how far ahead a depth of 1 is.
    near: f32,
    /// Is how large a pixel is at a distance of a meter.
    pixel: f32,
    thickness: f32,
    fade: Vec2,
    /// Is how many groups there are.
    count: u32,
    blocks: u32,
}

/// Is a strip of the picture in which each ray is as long as a group.
#[derive(Clone, Copy, Debug, Default, ShaderType)]
struct Block {
    /// Is where it begins on the axis along which the light mostly goes.
    start: i32,
    /// Is where its first ray is on the other axis, at the side that is away from the sun.
    first: i32,
    /// Is how many groups all blocks before have.
    before: u32,
    /// Is 1 if the light mostly goes up or down, plus 2 if this is beyond the sun on that axis.
    way: u32,
}

/// Returns strips whose rays meet every pixel of a picture, and how many groups all of them have.
fn blocks(middle: Vec2, size: UVec2) -> (Vec<Block>, u32) {
    let mut blocks = Vec::new();
    let mut before = 0;
    for way in 0..4 {
        let (middle, size) = match way & 1 {
            0 => (middle, size),
            _ => (middle.yx(), size.yx()),
        };
        let (away, far) = match way & 2 {
            0 => (-1.0, 0),
            _ => (1.0, LONG as i32 - 1),
        };
        for start in (0..size.x as i32).step_by(LONG as usize) {
            let widest = away * ((start + far) as f32 + 0.5 - middle.x);
            if widest <= 0.0 {
                continue;
            }
            let narrowest = (widest - (LONG - 1) as f32).max(0.5);
            // Rays get closer to each other toward the sun, so some of them only meet the picture there.
            let spread = widest / narrowest;
            let [low, high] = [-middle.y, size.y as f32 - middle.y];
            let low = if low < 0.0 { low * spread } else { low };
            let high = if high > 0.0 { high * spread } else { high };
            // Everything farther aside belongs to the strips of the other axis.
            let (low, high) = (low.max(-widest - 1.0), high.min(widest + 1.0));
            if low >= high {
                continue;
            }
            let [first, last] = [low, high].map(|end| (end + middle.y).floor() as i32);
            blocks.push(Block {
                start,
                first,
                before,
                way,
            });
            before += (last - first + 1) as u32;
        }
    }
    (blocks, before)
}

impl Sun {
    /// Returns how the sun in this direction shines into a view, or nothing for one without perspective.
    fn new(to_sun: Vec3, clip_from_view: Mat4, clip_from_world: Mat4, size: UVec2) -> Option<Self> {
        if to_sun == Vec3::ZERO || clip_from_view.w_axis.w == 1.0 {
            return None;
        }
        let size = size.as_vec2();
        let sun = clip_from_world * to_sun.extend(0.0);
        let side = if sun.w >= 0.0 { 1.0 } else { -1.0 };
        // A sun that is exactly beside the camera would be infinitely far away in the picture.
        let least = ((sun.xy().abs() * size).max_element() / 262_144.0).max(0.000_128);
        let on_view = sun.xy() / (side * sun.w.abs().max(least));
        Some(Sun {
            middle: (on_view * vec2(0.5, -0.5) + 0.5) * size,
            side,
            near: clip_from_view.w_axis.z,
            pixel: 2.0 / (size.y * clip_from_view.y_axis.y),
            thickness: THICKNESS,
            fade: FADE,
            ..default()
        })
    }
}

/// Creates the picture, which is a single pixel in the light until a camera needs more.
pub(super) fn create(mut images: ResMut<Assets<Image>>) -> Result {
    images.insert(&CONTACT, picture(UVec2::ONE))?;
    Ok(())
}

fn picture(size: UVec2) -> Image {
    let mut picture = Image::new_uninit(
        size.to_extents(),
        TextureDimension::D2,
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    picture.texture_descriptor.usage =
        TextureUsages::TEXTURE_BINDING | TextureUsages::STORAGE_BINDING;
    picture
}

/// Makes room for the largest view of the map.
pub(super) fn grow(
    views: Query<&RenderTarget, With<MapView>>,
    mut stock: Stock,
    (mut room, mut is_new): (Local<UVec2>, Local<bool>),
) {
    // Bevy may prepare materials before a picture that came in the same frame.
    if std::mem::take(&mut *is_new) {
        stock.renew();
    }
    let sizes = views.iter().filter_map(|target| match target {
        RenderTarget::Image(target) => stock.images.get(&target.handle).map(Image::size),
        _ => None,
    });
    let needed = sizes.fold(*room, |needed, size| {
        needed.max(size.map(|side| side.next_multiple_of(ROOM)))
    });
    if needed != *room && stock.images.insert(&CONTACT, picture(needed)).is_ok() {
        (*room, *is_new) = (needed, true);
    }
}

/// Has the pipeline that fills the picture.
#[derive(Debug, Resource)]
pub(crate) struct Pass {
    layout: BindGroupLayoutDescriptor,
    shade: CachedComputePipelineId,
}

/// Creates the pipeline.
pub(crate) fn prepare(mut commands: Commands, assets: Res<AssetServer>, cache: Res<PipelineCache>) {
    let layout = BindGroupLayoutDescriptor::new(
        "contact shadows",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::COMPUTE,
            (
                uniform_buffer::<Sun>(false),
                storage_buffer_read_only::<Vec<Block>>(false),
                texture_depth_2d(),
                texture_storage_2d(TextureFormat::Rgba8Unorm, StorageTextureAccess::WriteOnly),
            ),
        ),
    );
    let shade = cache.queue_compute_pipeline(ComputePipelineDescriptor {
        label: Some("contact shadows".into()),
        layout: vec![layout.clone()],
        shader: load_embedded_asset!(assets.as_ref(), "shade.wesl"),
        ..default()
    });
    commands.insert_resource(Pass { layout, shade });
}

/// Fills the picture for a camera of the map, unless its shadows have the lowest level.
pub(crate) fn shade(
    view: ViewQuery<(
        &MapView,
        &ExtractedView,
        &ViewPrepassTextures,
        Option<&ShadowFilteringMethod>,
    )>,
    (pass, cache): (Option<Res<Pass>>, Res<PipelineCache>),
    images: Res<RenderAssets<GpuImage>>,
    queue: Res<RenderQueue>,
    mut context: RenderContext,
) {
    let (map, view, prepass, filter) = view.into_inner();
    if filter == Some(&ShadowFilteringMethod::Hardware2x2) {
        return;
    }
    let clip_from_world = view.clip_from_view * view.world_from_view.to_matrix().inverse();
    let size = view.viewport.zw();
    let sun = Sun::new(map.sun, view.clip_from_view, clip_from_world, size);
    let (Some(pass), Some(mut sun), Some(picture), Some(depths)) =
        (pass, sun, images.get(&CONTACT), prepass.depth_only_view())
    else {
        return;
    };
    let Some(pipeline) = cache.get_compute_pipeline(pass.shade) else {
        return;
    };
    let (blocks, count) = blocks(sun.middle, size);
    (sun.count, sun.blocks) = (count, blocks.len() as u32);
    let device = context.render_device();
    let (mut sun, mut blocks) = (UniformBuffer::from(sun), StorageBuffer::from(blocks));
    sun.write_buffer(device, &queue);
    blocks.write_buffer(device, &queue);
    let (Some(sun), Some(blocks)) = (sun.binding(), blocks.binding()) else {
        return;
    };
    let group = device.create_bind_group(
        "contact shadows",
        &cache.get_bind_group_layout(&pass.layout),
        &BindGroupEntries::sequential((sun, blocks, depths, &picture.texture_view)),
    );
    let recorder = context.diagnostic_recorder();
    let recorder = recorder.as_deref();
    let mut shading = context
        .command_encoder()
        .begin_compute_pass(&ComputePassDescriptor {
            label: Some("contact shadows"),
            timestamp_writes: None,
        });
    let span = recorder.pass_span(&mut shading, "contact shadows");
    shading.set_pipeline(pipeline);
    shading.set_bind_group(0, &group, &[]);
    shading.dispatch_workgroups(ROW.min(count), count.div_ceil(ROW), 1);
    span.end(&mut shading);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Returns the pixels that a group draws, as the shader finds them.
    fn pixels(block: &Block, ray: u32, middle: Vec2) -> impl Iterator<Item = IVec2> {
        let is_wide = block.way & 1 == 0;
        let middle = if is_wide { middle } else { middle.yx() };
        let away = if block.way & 2 == 2 { 1.0 } else { -1.0 };
        let last = block.start + if away > 0.0 { LONG as i32 - 1 } else { 0 };
        let widest = away * (last as f32 + 0.5 - middle.x);
        let ray = block.first + ray as i32;
        let aside = ray as f32 + 0.5;
        let slope = (aside - middle.y) / widest;
        (block.start..block.start + LONG as i32).filter_map(move |pixel| {
            let left = away * (pixel as f32 + 0.5 - middle.x);
            let place = aside + slope * (left - widest);
            let here = place.floor();
            let next = here + if place - here > 0.5 { 1.0 } else { -1.0 };
            let draws = |here: &f32| {
                let offset = here + 0.5 - middle.y;
                let is_aside = match is_wide {
                    true => offset.abs() > left,
                    false => offset.abs() >= left,
                };
                let own = here + 0.5 + offset / left * (widest - left);
                left > 0.0 && !is_aside && own.floor() as i32 == ray
            };
            let drawn = [here, next].into_iter().find(draws)?;
            let pixel = ivec2(pixel, drawn as i32);
            Some(if is_wide { pixel } else { pixel.yx() })
        })
    }

    #[test]
    fn exactly_one_ray_draws_each_pixel_wherever_the_sun_is() {
        let size = uvec2(300, 170);
        for middle in [
            vec2(150.3, 80.7),
            vec2(0.0, 0.0),
            vec2(299.9, 40.0),
            vec2(-90.0, 85.0),
            vec2(310.0, -500.0),
            vec2(-4000.7, 9000.3),
            vec2(100_000.0, -131_072.0),
            vec2(-131_072.0, 70.0),
            vec2(20.5, 131_072.0),
        ] {
            let (blocks, count) = blocks(middle, size);
            let mut rays = vec![0; (size.x * size.y) as usize];
            for (index, block) in blocks.iter().enumerate() {
                let next = blocks.get(index + 1).map_or(count, |next| next.before);
                for pixel in (0..next - block.before).flat_map(|ray| pixels(block, ray, middle)) {
                    let pixel = pixel.as_uvec2();
                    if pixel.cmplt(size).all() {
                        rays[(pixel.y * size.x + pixel.x) as usize] += 1;
                    }
                }
            }
            // Several would draw it differently, and another one would win in each frame.
            let most = rays.iter().max();
            assert!(
                most <= Some(&1),
                "{most:?} rays draw a pixel around {middle}"
            );
            let missing = rays.iter().filter(|rays| **rays == 0).count();
            // The sun itself may hide right behind the middle of a single pixel.
            assert!(missing <= 1, "{missing} pixels are missing around {middle}");
            let needed = (size.x * size.y).div_ceil(LONG);
            assert!(count < needed * 3, "{count} groups instead of {needed}");
        }
    }
}
