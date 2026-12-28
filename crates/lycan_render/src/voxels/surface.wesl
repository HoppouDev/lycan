//! Shows the voxels as a solid shape with light and shadow.

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;
import lycan_render::voxels::picture::{COVER, Drawn, NOTHING, backdrop_depth, depth_of_map, distance_of, figures, layer, layer_depth, on_backdrop, over_map};
import lycan_render::voxels::rays::{MOST_STEPS, PAST, Ray, next, range, ray, sight_aside};
import lycan_render::voxels::volume::{Brick, color, level, level_in, level_near, rays, unpack, view};

/// Is the length of a step to the surface, which is short enough to not jump over thin shapes.
const STEP: f32 = 0.7;
/// Is the longest step to something that is only in the way of light, where edges are soft anyway.
const LIGHT_STEP: f32 = 1.4;
/// Is how wide the sun is, which makes the edges of shadows soft.
const SUN_SIZE: f32 = 0.06;
/// Is the light of the sun, and of the sky from all sides.
const SUN: f32 = 1.1;
const SKY: f32 = 0.5;
/// Is how much light surfaces throw back at each other.
const BOUNCE: f32 = 0.5;
/// Is how far the sky can be hidden by something in meters.
const SKY_DISTANCE: f32 = 12.0;

/// Is where a ray is in the solid shape.
struct Hit {
    /// Has no highest level when the ray hits nothing.
    brick: Brick,
    at: f32,
}

/// Returns where a ray with steps of this length is in the solid shape for the first time.
fn march(ray: Ray, start: f32, end: f32, length: f32) -> Hit {
    var at = start;
    for (var i = 0u; i < MOST_STEPS; i++) {
        let stop = next(ray, at, end, rays.least);
        if stop.brick.highest == 0.0 {
            return Hit(stop.brick, NOTHING);
        }
        for (at = stop.start; at < stop.end; at += length) {
            if level_in(stop.brick, ray.origin + ray.direction * at) >= rays.least {
                return Hit(stop.brick, at);
            }
        }
        at = max(at, stop.end + PAST);
    }
    return Hit(unpack(0u, vec3<f32>(0.0)), NOTHING);
}

/// Returns where the surface is exactly, when it is in the step before a hit.
fn refine(ray: Ray, hit: Hit) -> f32 {
    // Each has how far the ray is, and how much more than the least level is there.
    var out = vec2<f32>(hit.at - STEP, 0.0);
    out.y = level_near(hit.brick, ray.origin + ray.direction * out.x) - rays.least;
    var inside = vec2<f32>(hit.at, 0.0);
    inside.y = level_in(hit.brick, ray.origin + ray.direction * inside.x) - rays.least;
    var at = hit.at;
    for (var i = 0u; i < 2u && out.y < 0.0; i++) {
        // The level hardly bends within a step, so a straight line finds the place.
        at = mix(out.x, inside.x, out.y / (out.y - inside.y));
        let more = level_near(hit.brick, ray.origin + ray.direction * at) - rays.least;
        if more >= 0.0 {
            inside = vec2<f32>(at, more);
        } else {
            out = vec2<f32>(at, more);
        }
    }
    return at;
}

/// Returns the direction in which the level falls the most, at a place in a brick or close to it.
fn normal(brick: Brick, place: vec3<f32>) -> vec3<f32> {
    let by = vec2<f32>(1.0, 0.0);
    let falls = vec3<f32>(
        level_near(brick, place - by.xyy) - level_near(brick, place + by.xyy),
        level_near(brick, place - by.yxy) - level_near(brick, place + by.yxy),
        level_near(brick, place - by.yyx) - level_near(brick, place + by.yyx),
    );
    return normalize(falls + vec3<f32>(0.0, 1e-6, 0.0));
}

/// Returns two numbers from 0 to 1 that fill a square evenly over time, and differ for each pixel.
fn random(pixel: vec2<f32>, salt: u32) -> vec2<f32> {
    // This is the hash pcg3d from "Hash Functions for GPU Rendering" by Jarzynski and Olano.
    var v = vec3<u32>(vec2<u32>(pixel), salt) * 1664525u + 1013904223u;
    v.x += v.y * v.z;
    v.y += v.z * v.x;
    v.z += v.x * v.y;
    v ^= v >> vec3<u32>(16u);
    v.x += v.y * v.z;
    v.y += v.z * v.x;
    v.z += v.x * v.y;
    let first = vec2<f32>(v.xy >> vec2<u32>(8u)) / 16777216.0;
    // This is the sequence R2 by Martin Roberts, which needs far fewer frames than random numbers.
    return fract(first + f32(rays.frame) * vec2<f32>(0.7548776662, 0.5698402910));
}

/// Returns an even spread of directions.
fn sphere(random: vec2<f32>) -> vec3<f32> {
    let y = random.x * 2.0 - 1.0;
    let angle = random.y * 6.2831853;
    return vec3<f32>(vec2<f32>(cos(angle), sin(angle)) * sqrt(1.0 - y * y), y).xzy;
}

/// Returns the light at a place on the surface.
fn light(place: vec3<f32>, normal: vec3<f32>, pixel: vec2<f32>) -> vec3<f32> {
    // The first frame has no random numbers, so that nothing flickers while something moves.
    let is_first = rays.frame == 0u;
    let start = place + normal * 1.5;
    // Without any smoothing, there are shapes that are thinner than the longest step.
    let length = min(LIGHT_STEP, rays.step);
    let spread = select(sphere(random(pixel, 0u)) * SUN_SIZE, vec3<f32>(0.0), is_first);
    let to_sun = ray(start, normalize(rays.sun + spread));
    var sun = saturate(dot(normal, rays.sun));
    if sun > 0.0 && march(to_sun, 0.0, range(to_sun).y, length).at < NOTHING {
        sun = 0.0;
    }

    var sky = vec3<f32>(1.0);
    if is_first {
        for (var distance = 2.0; distance < 20.0; distance *= 2.0) {
            let near = level(place + (normal + vec3<f32>(0.0, 0.5, 0.0)) * distance);
            sky *= 1.0 - 0.3 * smoothstep(rays.least * 0.6, rays.least * 1.2, near);
        }
    } else {
        let to_sky = ray(start, normalize(normal + sphere(random(pixel, 1u))));
        let hit = march(to_sky, 0.0, min(range(to_sky).y, SKY_DISTANCE / rays.voxel), length);
        if hit.at < NOTHING {
            sky = color(hit.brick, to_sky.origin + to_sky.direction * hit.at) * BOUNCE;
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

/// Draws the surface into the layer.
@fragment
fn surface(in: FullscreenVertexOutput) -> Drawn {
    let sight = sight_aside(in.position.xy);
    let behind = depth_of_map(vec2<i32>(in.position.xy));
    let end = min(sight.end, distance_of(behind) / sight.away);
    let start = come_out(sight.ray, sight.start, end);
    let hit = march(sight.ray, start, end, STEP);
    if hit.at == NOTHING {
        // This counts for the average as well, which makes edges smooth.
        return Drawn(vec4<f32>(0.0), 0.0);
    }
    let at = refine(sight.ray, hit);
    let place = sight.ray.origin + sight.ray.direction * at;
    let normal = normal(hit.brick, place);
    let lit = color(hit.brick, place) * light(place, normal, in.position.xy);
    // The depth is 1 at the near plane and 0 infinitely far away.
    return Drawn(vec4<f32>(lit, 1.0), view.clip_from_view[3][2] / (at * sight.away));
}

/// Returns the depth of the surface or of the map, whichever is nearer.
fn solid_depth(pixel: vec2<i32>) -> f32 {
    return max(textureLoad(layer_depth, pixel, 0), textureLoad(backdrop_depth, on_backdrop(pixel), 0));
}

/// Shows the surface where no figure is in front of it.
@fragment
fn show_surface(in: FullscreenVertexOutput) -> Drawn {
    let pixel = vec2<i32>(in.position.xy);
    let lit = over_map(textureLoad(layer, pixel, 0), pixel);
    if lit.a == 0.0 {
        discard;
    }
    // At an edge, the last frame may have looked past the surface, but the pixels around it know.
    var depth = solid_depth(pixel);
    if depth == 0.0 {
        let last = vec2<i32>(textureDimensions(layer_depth)) - 1;
        for (var i = 0; i < 9; i++) {
            depth = max(depth, solid_depth(clamp(pixel + vec2<i32>(i % 3, i / 3) - 1, vec2<i32>(0), last)));
        }
    }
    // Someone behind the surface shines through, because people often stand in it.
    let cover = select(1.0, COVER, textureLoad(figures, pixel, 0) > 0.0);
    return Drawn(lit * cover, depth);
}
