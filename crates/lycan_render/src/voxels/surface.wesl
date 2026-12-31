//! Shows the voxels as a solid shape with light and shadow.

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;
import lycan_render::voxels::picture::{Drawn, NOTHING, backdrop, backdrop_depth, layer, layer_depth, on_backdrop, over_map};
import lycan_render::voxels::rays::{MOST_STEPS, PAST, Ray, next, range, ray, sight_at};
import lycan_render::voxels::volume::{Brick, color, level, level_in, level_near, rays, unpack, view};

/// Is the length of a step to the surface, which is short enough to not jump over thin shapes.
const STEP: f32 = 0.7;
/// Is the longest step to something that is only in the way of light, whose edges matter less.
const LIGHT_STEP: f32 = 1.4;
/// Is the light of the sun, and of the sky from all sides.
const SUN: f32 = 1.1;
const SKY: f32 = 0.5;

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

/// Returns the light at a place on the surface.
fn light(place: vec3<f32>, normal: vec3<f32>) -> vec3<f32> {
    let to_sun = ray(place + normal * 1.5, normalize(rays.sun));
    // Without any smoothing, there are shapes that are thinner than the longest step.
    let length = min(LIGHT_STEP, rays.step);
    var sun = saturate(dot(normal, rays.sun));
    if sun > 0.0 && march(to_sun, 0.0, range(to_sun).y, length).at < NOTHING {
        sun = 0.0;
    }
    var sky = 1.0;
    for (var distance = 2.0; distance < 20.0; distance *= 2.0) {
        let near = level(place + (normal + vec3<f32>(0.0, 0.5, 0.0)) * distance);
        sky *= 1.0 - 0.3 * smoothstep(rays.least * 0.6, rays.least * 1.2, near);
    }
    return vec3<f32>(sun * SUN + sky * SKY);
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
    let sight = sight_at(in.position.xy);
    // The map can't end it, because people on it move while this stays.
    let start = come_out(sight.ray, sight.start, sight.end);
    let hit = march(sight.ray, start, sight.end, STEP);
    if hit.at == NOTHING {
        return Drawn(vec4<f32>(0.0), 0.0);
    }
    let at = refine(sight.ray, hit);
    let place = sight.ray.origin + sight.ray.direction * at;
    let normal = normal(hit.brick, place);
    let lit = color(hit.brick, place) * light(place, normal);
    // The depth is 1 at the near plane and 0 infinitely far away.
    return Drawn(vec4<f32>(lit, 1.0), view.clip_from_view[3][2] / (at * sight.away));
}

/// Shows the surface where neither the map nor a figure is in front of it.
@fragment
fn show_surface(in: FullscreenVertexOutput) -> Drawn {
    let pixel = vec2<i32>(in.position.xy);
    let map = on_backdrop(pixel);
    var lit = over_map(textureLoad(layer, pixel, 0), pixel);
    let depth = textureLoad(layer_depth, pixel, 0);
    let map_depth = textureLoad(backdrop_depth, map, 0);
    if map_depth > depth {
        lit = textureLoad(backdrop, map, 0);
    }
    if lit.a == 0.0 {
        discard;
    }
    return Drawn(lit, max(depth, map_depth));
}
