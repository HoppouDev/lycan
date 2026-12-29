//! Shows the voxels as a glow that can be seen through.

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;
import lycan_render::voxels::picture::{Drawn, backdrop_depth, depth_of_map, distance_of, figures, layer, layer_depth, on_backdrop, over_map};
import lycan_render::voxels::rays::{MOST_STEPS, PAST, Sight, first_share, next, sight, sight_aside};
import lycan_render::voxels::volume::{color, level_in, rays, view};

/// Is how much light can differ between rays that are 4 pixels apart.
///
/// With more, the pixels in between need rays of their own.
/// It is the square root of light, as that is close to how bright something looks.
const SAME_OF_4: f32 = 4.0 / 255.0;
/// Is the same for rays that are 2 pixels apart.
const SAME_OF_2: f32 = 8.0 / 255.0;

/// Is how much farther the map can be at a pixel than between the rays around it, in meters.
///
/// With more, the pixel needs a ray of its own.
const SAME_DISTANCE: f32 = 0.1;
/// Is how far something on the map can move in meters before the fog in front of it is another one.
const MOVED: f32 = 0.3;
/// Is the same as a share of its distance, because far slopes and leaves differ from pixel to pixel.
const MOVED_FAR: f32 = 0.01;

/// Returns the fog at a pixel by the rays around it, unless they differ too much.
///
/// They are 2 pixels apart, and `apart` pixels in the picture of the map.
fn blend(in: FullscreenVertexOutput, most: f32, apart: i32) -> vec4<f32> {
    let pixel = vec2<i32>(in.position.xy);
    let low = pixel >> vec2<u32>(1u);
    let near = textureLoad(layer, low, 0);
    let is_between = (pixel & vec2<i32>(1)) == vec2<i32>(1);
    if !any(is_between) {
        return near;
    }
    let right = textureLoad(layer, low + vec2<i32>(1, 0), 0);
    let below = textureLoad(layer, low + vec2<i32>(0, 1), 0);
    let across = textureLoad(layer, low + vec2<i32>(1, 1), 0);
    let least = sqrt(min(min(near, right), min(below, across)));
    let highest = sqrt(max(max(near, right), max(below, across)));
    if any(highest.rgb - least.rgb > vec3<f32>(most)) {
        discard;
    }
    let share = select(vec2<f32>(0.0), vec2<f32>(0.5), is_between);
    // The depth of something flat changes evenly over the picture, unlike its distance.
    let depths = vec4<f32>(
        depth_of_map(low * apart),
        depth_of_map((low + vec2<i32>(1, 0)) * apart),
        depth_of_map((low + vec2<i32>(0, 1)) * apart),
        depth_of_map((low + 1) * apart),
    );
    let across_low = mix(depths.xz, depths.yw, share.x);
    let expected = mix(across_low.x, across_low.y, share.y);
    let here = depth_of_map(pixel * (apart / 2));
    let is_flat = abs(here - expected) * view.clip_from_view[3][2] <= SAME_DISTANCE * here * expected;
    // Without any fog around it, there is none in front of something that is nearer.
    let is_clear = highest.a == 0.0 && here >= min(min(depths.x, depths.y), min(depths.z, depths.w));
    if !is_flat && !is_clear {
        discard;
    }
    return mix(mix(near, right, share.x), mix(below, across, share.x), share.y);
}

/// Fills every second pixel in both directions where no more rays are needed, and leaves out others.
///
/// This is not a part of [`fog_of_2`], because the graphics card finishes neighbors together. All of
/// them would take as long as those with a ray.
@fragment
fn blend_of_4(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    return blend(in, SAME_OF_4, 4);
}

/// Fills the layer where no more rays are needed, and leaves out other pixels.
@fragment
fn blend_of_2(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    return blend(in, SAME_OF_2, 2);
}

/// Returns the fog behind a pixel in this frame of the layer.
fn glow_aside(pixel: vec2<f32>) -> vec4<f32> {
    let distance = distance_of(depth_of_map(vec2<i32>(pixel)));
    return glow(sight_aside(pixel), first_share(), distance + rays.deep);
}

/// Draws the fog for every fourth pixel in both directions.
@fragment
fn fog_of_4(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    return glow_aside(floor(in.position.xy) * 4.0 + 0.5);
}

/// Draws the fog for every second pixel in both directions, where it is not filled yet.
@fragment
fn fog_of_2(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    return glow_aside(floor(in.position.xy) * 2.0 + 0.5);
}

/// Draws the fog into the layer, where it is not filled yet.
@fragment
fn fog(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    return glow_aside(in.position.xy);
}

/// Returns the pixel at or next to this one where the map was as far away in its first frame.
///
/// Edges only shake by less than a pixel, so without one, something moved, and this returns -1.
fn same_place(pixel: vec2<i32>, distance: f32) -> vec2<i32> {
    var least = max(MOVED, distance * MOVED_FAR);
    if abs(distance - distance_of(textureLoad(layer_depth, pixel, 0))) <= least {
        return pixel;
    }
    var same = vec2<i32>(-1);
    let last = vec2<i32>(textureDimensions(layer_depth)) - 1;
    for (var i = 0; i < 9; i++) {
        let near = clamp(pixel + vec2<i32>(i % 3, i / 3) - 1, vec2<i32>(0), last);
        let apart = abs(distance - distance_of(textureLoad(layer_depth, near, 0)));
        if apart <= least {
            least = apart;
            same = near;
        }
    }
    return same;
}

/// Shows the fog and the map, which end where a figure is.
@fragment
fn show_fog(in: FullscreenVertexOutput) -> Drawn {
    let pixel = vec2<i32>(in.position.xy);
    let depth = textureLoad(figures, pixel, 0);
    let behind = textureLoad(backdrop_depth, on_backdrop(pixel), 0);
    if depth > 0.0 && depth >= behind {
        return Drawn(glow(sight(in.uv), 0.5, distance_of(depth)), depth);
    }
    // The fog ends where the map was in its first frame, but people on it go on.
    let distance = distance_of(behind);
    let same = same_place(pixel, distance);
    if same.x < 0 {
        let deep = select(rays.deep, 0.0, behind > textureLoad(layer_depth, pixel, 0));
        return Drawn(over_map(glow(sight(in.uv), 0.5, distance + deep), pixel), behind);
    }
    return Drawn(over_map(textureLoad(layer, same, 0), pixel), behind);
}

/// Returns the light of the fog up to a distance in meters straight ahead, and how much it hides.
///
/// The ray first looks after this share of a step.
fn glow(sight: Sight, share: f32, distance: f32) -> vec4<f32> {
    let ray = sight.ray;
    let first = sight.start + rays.step * share;
    // Each look stands for half of a step on both sides, but there is nothing behind the volume.
    let last = min(sight.end, distance / sight.away + rays.step * 0.5);
    var glow = vec3<f32>(0.0);
    var clear = 1.0;
    // Counts the steps from the start, so that neighbors always look at the same distances.
    var step = 0.0;
    var at = first;
    for (var i = 0u; i < MOST_STEPS && clear > 0.01; i++) {
        let stop = next(ray, at, last, rays.least);
        if stop.brick.highest == 0.0 {
            break;
        }
        // Rounding must not leave out a step that is exactly at the start.
        step = max(step, ceil((stop.start - first) / rays.step - 0.001));
        for (at = first + step * rays.step; at < stop.end; at = first + step * rays.step) {
            let place = ray.origin + ray.direction * at;
            let heat = (level_in(stop.brick, place) - rays.least) / (1.0 - rays.least);
            if heat > 0.0 {
                let length = min(rays.step, last - at);
                let hidden = 1.0 - exp(-heat * heat * rays.fog * rays.voxel * length);
                glow += clear * hidden * color(stop.brick, place);
                clear *= 1.0 - hidden;
            }
            step += 1.0;
        }
        at = max(at, stop.end + PAST);
    }
    return vec4<f32>(glow, 1.0 - clear);
}
