//! Sends rays through the voxels, which are either a lit surface or a fog.
//!
//! Distances are in voxels, and places are counted from the lowest corner of the volume.

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;
import bevy_render::view::View;

struct Rays {
    /// Is the lowest corner of the volume in meters.
    low: vec3<f32>,
    /// Is the side of a voxel in meters.
    voxel: f32,
    /// Is how many blocks the volume has on each axis.
    blocks: vec3<u32>,
    /// Is the level where the surface is, and where the fog starts.
    least: f32,
    /// Is how many bricks the textures have on each axis.
    bricks: vec3<u32>,
    /// Is the level that gets the first color.
    cold: f32,
    /// Points to the sun.
    sun: vec3<f32>,
    /// Is the level that gets the last color.
    hot: f32,
    /// Is how much light a meter of the hottest fog holds back.
    fog: f32,
    /// Counts the frames of the same picture.
    frame: u32,
    /// Is how far beside the middle of a pixel this frame looks, in pixels.
    aside: vec2<f32>,
}

@group(0) @binding(0) var<uniform> view: View;
@group(0) @binding(1) var<uniform> rays: Rays;
@group(0) @binding(2) var<storage, read> nodes: array<u32>;
@group(0) @binding(3) var levels: texture_3d<f32>;
@group(0) @binding(4) var corners: texture_3d<f32>;
@group(0) @binding(5) var smooth_sampler: sampler;
@group(0) @binding(6) var figures: texture_depth_2d;
@group(0) @binding(7) var<storage, read> viridis: array<vec4<f32>>;

/// Is the picture of the voxels without people, which only the last pass reads.
@group(1) @binding(0) var layer: texture_2d<f32>;
@group(1) @binding(1) var layer_depth: texture_depth_2d;

/// Is the side of a brick in voxels, and of a block in bricks.
const SIDE: f32 = 8.0;
/// Is the side of a brick with its border.
const BORDERED: f32 = 10.0;
/// Is the length of a step, which is short enough to not jump over thin shapes.
const STEP: f32 = 0.7;
/// Is how far behind a wall a ray goes on, so that rounding can't hold it there.
const PAST: f32 = 0.01;
/// Ends rays that would go on forever because of rounding.
const MOST_STEPS: u32 = 2000u;
/// Is the distance of a ray that hits nothing.
const NOTHING: f32 = 1e9;

/// Is how wide the sun is, which makes the edges of shadows soft.
const SUN_SIZE: f32 = 0.06;
/// Is the light of the sun, and of the sky from all sides.
const SUN: f32 = 1.1;
const SKY: f32 = 0.5;
/// Is how much light surfaces throw back at each other.
const BOUNCE: f32 = 0.5;
/// Is how far the sky can be hidden by something in meters.
const SKY_DISTANCE: f32 = 12.0;

/// Is how much of a figure the surface hides.
const COVER: f32 = 0.6;

struct Ray {
    origin: vec3<f32>,
    direction: vec3<f32>,
}

/// Returns the number of a place in a box.
fn index(place: vec3<i32>, size: vec3<i32>) -> u32 {
    return u32(place.x + size.x * (place.y + size.y * place.z));
}

/// Returns the level in a brick at a place that is counted from the brick's corner.
fn level_in(number: u32, place: vec3<f32>) -> f32 {
    let brick = number - 1u;
    let row = rays.bricks.x;
    let at = vec3<u32>(brick % row, brick / row % rays.bricks.y, brick / (row * rays.bricks.y));
    let texel = vec3<f32>(at) * BORDERED + 1.0 + place;
    return textureSampleLevel(levels, smooth_sampler, texel / (vec3<f32>(rays.bricks) * BORDERED), 0.0).r;
}

/// Returns the number of the brick at a place, or 0 without one.
fn find(brick: vec3<i32>) -> u32 {
    let blocks = vec3<i32>(rays.blocks);
    let block = brick >> vec3<u32>(3u);
    if any(brick < vec3<i32>(0)) || any(block >= blocks) {
        return 0u;
    }
    let node = nodes[index(block, blocks)];
    if node == 0u {
        return 0u;
    }
    return nodes[node + index(brick & vec3<i32>(7), vec3<i32>(8))];
}

fn level(place: vec3<f32>) -> f32 {
    let brick = floor(place / SIDE);
    let number = find(vec3<i32>(brick));
    if number == 0u {
        return 0.0;
    }
    return level_in(number, place - brick * SIDE);
}

/// Returns the color for the time that people spent around a place.
fn color(place: vec3<f32>) -> vec3<f32> {
    let brick = floor(place / SIDE);
    let number = find(vec3<i32>(brick));
    if number == 0u {
        return viridis[0].rgb;
    }
    let row = rays.bricks.x;
    let at = vec3<u32>((number - 1u) % row, (number - 1u) / row % rays.bricks.y, (number - 1u) / (row * rays.bricks.y));
    // Each corner is the middle of a texel, so nothing of other bricks is blended in.
    let texel = vec3<f32>(at) * 2.0 + 0.5 + (place / SIDE - brick);
    let around = textureSampleLevel(corners, smooth_sampler, texel / (vec3<f32>(rays.bricks) * 2.0), 0.0).r;
    let heat = saturate((around - rays.cold) / max(rays.hot - rays.cold, 1e-4)) * 255.0;
    return mix(viridis[u32(heat)].rgb, viridis[min(u32(heat) + 1u, 255u)].rgb, fract(heat));
}

/// Returns where a ray leaves a cube.
fn leave(ray: Ray, low: vec3<f32>, side: f32) -> f32 {
    let walls = (low + side * step(vec3<f32>(0.0), ray.direction) - ray.origin) / ray.direction;
    return min(walls.x, min(walls.y, walls.z));
}

/// Returns where a ray is in the volume, which is nowhere when the end comes first.
fn range(ray: Ray) -> vec2<f32> {
    let size = vec3<f32>(rays.blocks) * SIDE * SIDE;
    let a = -ray.origin / ray.direction;
    let b = (size - ray.origin) / ray.direction;
    let near = min(a, b);
    let far = max(a, b);
    return vec2<f32>(
        max(max(near.x, max(near.y, near.z)), 0.0),
        min(far.x, min(far.y, far.z)) - PAST,
    );
}

/// Is the next brick on the way of a ray.
struct Stop {
    /// Is the number of the brick, or 0 when there is none left.
    number: u32,
    low: vec3<f32>,
    /// Is where the ray is in it, and where it leaves it.
    start: f32,
    end: f32,
}

/// Goes on to the next brick from `start` on, and jumps over empty blocks on the way.
fn next(ray: Ray, start: f32, end: f32) -> Stop {
    let blocks = vec3<i32>(rays.blocks);
    var at = start;
    for (var i = 0u; i < MOST_STEPS && at < end; i++) {
        let brick = vec3<i32>(floor((ray.origin + ray.direction * at) / SIDE));
        let block = clamp(brick >> vec3<u32>(3u), vec3<i32>(0), blocks - 1);
        let node = nodes[index(block, blocks)];
        if node == 0u {
            at = max(leave(ray, vec3<f32>(block) * SIDE * SIDE, SIDE * SIDE), at) + PAST;
            continue;
        }
        let low = vec3<f32>(brick) * SIDE;
        let out = max(leave(ray, low, SIDE), at);
        let number = nodes[node + index(brick & vec3<i32>(7), vec3<i32>(8))];
        if number != 0u {
            return Stop(number, low, at, min(out, end));
        }
        at = out + PAST;
    }
    return Stop(0u, vec3<f32>(0.0), end, end);
}

/// Returns where a ray first reaches the surface.
fn march(ray: Ray, start: f32, end: f32) -> f32 {
    var at = start;
    for (var i = 0u; i < MOST_STEPS; i++) {
        let stop = next(ray, at, end);
        if stop.number == 0u {
            return NOTHING;
        }
        let origin = ray.origin - stop.low;
        for (at = stop.start; at < stop.end; at += STEP) {
            if level_in(stop.number, origin + ray.direction * at) >= rays.least {
                return refine(ray, at);
            }
        }
        at = max(at, stop.end + PAST);
    }
    return NOTHING;
}

/// Returns where the surface is exactly, when it is in the step before `far`.
fn refine(ray: Ray, far: f32) -> f32 {
    var ends = vec2<f32>(far - STEP, far);
    for (var i = 0u; i < 6u; i++) {
        let middle = (ends.x + ends.y) * 0.5;
        if level(ray.origin + ray.direction * middle) >= rays.least {
            ends.y = middle;
        } else {
            ends.x = middle;
        }
    }
    return ends.y;
}

/// Returns the direction in which the level falls the most.
fn normal(place: vec3<f32>) -> vec3<f32> {
    let by = vec2<f32>(1.0, 0.0);
    let falls = vec3<f32>(
        level(place - by.xyy) - level(place + by.xyy),
        level(place - by.yxy) - level(place + by.yxy),
        level(place - by.yyx) - level(place + by.yyx),
    );
    return normalize(falls + vec3<f32>(0.0, 1e-6, 0.0));
}

/// Returns three random numbers from 0 to 1 that differ for each pixel and frame.
fn random(pixel: vec2<f32>, salt: u32) -> vec3<f32> {
    // This is the hash pcg3d from "Hash Functions for GPU Rendering" by Jarzynski and Olano.
    var v = vec3<u32>(vec2<u32>(pixel), rays.frame * 4u + salt) * 1664525u + 1013904223u;
    v.x += v.y * v.z;
    v.y += v.z * v.x;
    v.z += v.x * v.y;
    v ^= v >> vec3<u32>(16u);
    v.x += v.y * v.z;
    v.y += v.z * v.x;
    v.z += v.x * v.y;
    return vec3<f32>(v >> vec3<u32>(8u)) / 16777216.0;
}

/// Returns an even spread of directions.
fn sphere(random: vec2<f32>) -> vec3<f32> {
    let y = random.x * 2.0 - 1.0;
    let angle = random.y * 6.2831853;
    return vec3<f32>(vec2<f32>(cos(angle), sin(angle)) * sqrt(1.0 - y * y), y).xzy;
}

/// Keeps directions away from zero, by which rays are divided.
fn along(direction: vec3<f32>) -> vec3<f32> {
    return select(direction, vec3<f32>(1e-5), abs(direction) < vec3<f32>(1e-5));
}

/// Returns the light at a place on the surface.
fn light(place: vec3<f32>, normal: vec3<f32>, pixel: vec2<f32>) -> vec3<f32> {
    // The first frame has no random numbers, so that nothing flickers while something moves.
    let is_first = rays.frame == 0u;
    let start = place + normal * 1.5;
    let spread = select(sphere(random(pixel, 0u).xy) * SUN_SIZE, vec3<f32>(0.0), is_first);
    let to_sun = Ray(start, along(normalize(rays.sun + spread)));
    var sun = saturate(dot(normal, rays.sun));
    if sun > 0.0 && march(to_sun, 0.0, range(to_sun).y) < NOTHING {
        sun = 0.0;
    }

    var sky = vec3<f32>(1.0);
    if is_first {
        for (var distance = 2.0; distance < 20.0; distance *= 2.0) {
            let near = level(place + (normal + vec3<f32>(0.0, 0.5, 0.0)) * distance);
            sky *= 1.0 - 0.3 * smoothstep(rays.least * 0.6, rays.least * 1.2, near);
        }
    } else {
        let to_sky = Ray(start, along(normalize(normal + sphere(random(pixel, 1u).xy))));
        let hit = march(to_sky, 0.0, min(range(to_sky).y, SKY_DISTANCE / rays.voxel));
        if hit < NOTHING {
            sky = color(to_sky.origin + to_sky.direction * hit) * BOUNCE;
        }
    }
    return vec3<f32>(sun * SUN) + sky * SKY;
}

/// Returns where a ray comes out of the solid shape, for a camera that is in it.
fn come_out(ray: Ray, start: f32, end: f32) -> f32 {
    var at = start;
    for (var i = 0u; i < MOST_STEPS && at < end; i++) {
        if level(ray.origin + ray.direction * at) < rays.least {
            break;
        }
        at += STEP;
    }
    return at;
}

/// Is a ray from the camera.
struct Sight {
    ray: Ray,
    /// Is how far it goes away from the camera with each voxel, in meters.
    away: f32,
    start: f32,
    end: f32,
}

/// Returns the ray for a place on the screen, which goes from 0 to 1.
fn sight(uv: vec2<f32>) -> Sight {
    let screen = vec4<f32>(uv * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 1.0, 1.0);
    let near = view.view_from_clip * screen;
    let direction = normalize(near.xyz / near.w);
    let world = (view.world_from_view * vec4<f32>(direction, 0.0)).xyz;
    let ray = Ray((view.world_position - rays.low) / rays.voxel, along(world));
    let away = -direction.z * rays.voxel;
    let inside = range(ray);
    return Sight(ray, away, inside.x, inside.y);
}

/// Returns the ray for this frame of the layer.
fn sight_aside(in: FullscreenVertexOutput) -> Sight {
    return sight(in.uv + rays.aside / view.main_pass_viewport.zw);
}

struct Surface {
    @location(0) color: vec4<f32>,
    @builtin(frag_depth) depth: f32,
}

/// Draws the surface into the layer.
@fragment
fn surface(in: FullscreenVertexOutput) -> Surface {
    let sight = sight_aside(in);
    let start = come_out(sight.ray, sight.start, sight.end);
    let hit = march(sight.ray, start, sight.end);
    if hit == NOTHING {
        // This counts for the average as well, which makes edges smooth.
        return Surface(vec4<f32>(0.0), 0.0);
    }
    let place = sight.ray.origin + sight.ray.direction * hit;
    let normal = normal(place);
    let lit = color(place) * light(place, normal, in.position.xy);
    // The depth is 1 at the near plane and 0 infinitely far away.
    return Surface(vec4<f32>(lit, 1.0), view.clip_from_view[3][2] / (hit * sight.away));
}

/// Shows the surface where no figure is in front of it.
@fragment
fn show_surface(in: FullscreenVertexOutput) -> Surface {
    let pixel = vec2<i32>(in.position.xy);
    let lit = textureLoad(layer, pixel, 0);
    if lit.a == 0.0 {
        discard;
    }
    // At an edge, the last frame may have looked past the surface, but the pixels around it know.
    var depth = textureLoad(layer_depth, pixel, 0);
    if depth == 0.0 {
        let last = vec2<i32>(textureDimensions(layer_depth)) - 1;
        for (var i = 0; i < 9; i++) {
            let near = clamp(pixel + vec2<i32>(i % 3, i / 3) - 1, vec2<i32>(0), last);
            depth = max(depth, textureLoad(layer_depth, near, 0));
        }
    }
    // Someone behind the surface shines through, because people often stand in it.
    let cover = select(1.0, COVER, textureLoad(figures, pixel, 0) > 0.0);
    return Surface(lit * cover, depth);
}

/// Draws the fog into the layer.
@fragment
fn fog(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    return glow(sight_aside(in), random(in.position.xy, 2u).x, NOTHING);
}

/// Shows the fog, which ends where a figure is.
@fragment
fn show_fog(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(in.position.xy);
    let depth = textureLoad(figures, pixel, 0);
    if depth > 0.0 {
        return glow(sight(in.uv), 0.5, view.clip_from_view[3][2] / depth);
    }
    return textureLoad(layer, pixel, 0);
}

/// Returns the light of the fog up to a distance in meters straight ahead, and how much it hides.
///
/// The ray starts after this share of a step.
fn glow(sight: Sight, share: f32, distance: f32) -> vec4<f32> {
    let ray = sight.ray;
    var at = sight.start + STEP * share;
    var glow = vec3<f32>(0.0);
    var clear = 1.0;
    let end = min(sight.end, distance / sight.away);
    for (var i = 0u; i < MOST_STEPS && clear > 0.01; i++) {
        let stop = next(ray, at, end);
        if stop.number == 0u {
            break;
        }
        let origin = ray.origin - stop.low;
        for (at = stop.start; at < stop.end; at += STEP) {
            let heat = (level_in(stop.number, origin + ray.direction * at) - rays.least) / (1.0 - rays.least);
            if heat > 0.0 {
                let hidden = 1.0 - exp(-heat * heat * rays.fog * rays.voxel * STEP);
                glow += clear * hidden * color(ray.origin + ray.direction * at);
                clear *= 1.0 - hidden;
            }
        }
        at = max(at, stop.end + PAST);
    }
    return vec4<f32>(glow, 1.0 - clear);
}
