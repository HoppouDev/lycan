//! Says what the particles of each sort look like during their life.

import bevy_pbr::render::mesh_view_bindings::{lights, view};
import bevy_pbr::render::view_transformations::{depth_ndc_to_view_z, frag_coord_to_ndc, position_ndc_to_world};
import lycan_render::map::haze::haze::{behind_haze, haze_until};
import lycan_render::map::materials::behind::depth_behind;
import lycan_render::map::materials::units::INCH;
import lycan_render::map::sprites::light::light_at;

/// Is the brightest that anything gets, because the game has bloom for the rest.
const BRIGHTEST: f32 = 8.0;
/// Are how many pictures a splash has, and how many cells are on each side of its texture.
const PICTURES: f32 = 36.0;
const SHEET: f32 = 8.0;

/// Is a particle at the shown moment.
struct Seen {
    place: vec3<f32>,
    velocity: vec3<f32>,
    /// Is how much of its life is over, from 0 to 1.
    share: f32,
    color: vec4<f32>,
    /// Are its size at the start and at the end, how much higher than wide it is, and its roll.
    shape: vec4<f32>,
    ramp: f32,
}

/// Is a square that shows a particle.
struct Drawn {
    right: vec3<f32>,
    up: vec3<f32>,
    size: vec2<f32>,
    uv: vec2<f32>,
    color: vec4<f32>,
}

/// Returns how far a splash or a ring has grown after a share of its time, which is fast at first.
fn grown(share: f32) -> f32 {
    return share * (1.8867 + share * (0.3411 * share - 1.2277));
}

/// Returns the height between two points of a curve that is flat at both of them.
fn between(one: vec2<f32>, other: vec2<f32>, at: f32) -> f32 {
    return mix(one.y, other.y, smoothstep(one.x, other.x, at));
}

/// Returns a square that looks at the camera and is turned to the left by this many radians.
fn facing(size: vec2<f32>, roll: f32, uv: vec2<f32>, color: vec4<f32>) -> Drawn {
    let right = view.world_from_view[0].xyz;
    let up = view.world_from_view[1].xyz;
    let turned = vec2<f32>(cos(roll), sin(roll));
    return Drawn(right * turned.x + up * turned.y, up * turned.x - right * turned.y, size, uv, color);
}

/// Shows splashes, whose pictures go down one column after another.
fn spray(seen: Seen, uv: vec2<f32>) -> Drawn {
    let share = seen.share;
    let width = mix(seen.shape.x, seen.shape.y, grown(share));
    let picture = round(share * (PICTURES - 1.0));
    let part = (uv + vec2<f32>(floor(picture / SHEET), picture % SHEET)) / SHEET;
    let peak = vec2<f32>(0.411, 0.53);
    let shown = select(
        between(peak, vec2<f32>(1.0, 0.0), share), between(vec2<f32>(0.0), peak, share), share < peak.x);
    let size = vec2<f32>(width, width * seen.shape.z);
    return facing(size, seen.shape.w, part, seen.color * vec4<f32>(1.0, 1.0, 1.0, shown));
}

/// Shows rings, which lie on the water.
fn ring(seen: Seen, uv: vec2<f32>) -> Drawn {
    let share = seen.share;
    let size = vec2<f32>(seen.shape.y * grown(share));
    let shown = smoothstep(0.0, 0.1, share) * (1.0 - smoothstep(0.1, 1.0, share));
    let color = seen.color * vec4<f32>(1.0, 1.0, 1.0, shown);
    return Drawn(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 0.0, -1.0), size, uv, color);
}

/// Shows bubbles, which fade out.
fn bubble(seen: Seen, uv: vec2<f32>) -> Drawn {
    let shown = 1.0 - smoothstep(0.0, 1.0, seen.share);
    return facing(vec2<f32>(seen.shape.x), 0.0, uv, seen.color * vec4<f32>(1.0, 1.0, 1.0, shown));
}

/// Shows drops, which fly in their own direction and only turn around it.
fn drop(seen: Seen, uv: vec2<f32>) -> Drawn {
    let share = seen.share;
    // Those that someone shakes off grow and shrink again.
    let there = smoothstep(0.0, 0.4, share) * (1.0 - smoothstep(0.8, 1.0, share));
    let size = vec2<f32>(seen.shape.x * mix(1.0, there, seen.ramp));
    let up = normalize(seen.velocity + vec3<f32>(0.0, 1e-6, 0.0));
    let right = normalize(cross(up, view.world_position - seen.place));
    return Drawn(right, up, size, uv, seen.color);
}

/// Shows sparkles, which shine at once and get dim slowly.
fn sparkle(seen: Seen, uv: vec2<f32>) -> Drawn {
    let share = seen.share;
    let bright = smoothstep(0.0, 0.2, share) * (1.0 - smoothstep(0.2, 1.0, share)) * 500.0;
    let width = smoothstep(0.0, 0.1, share) * mix(0.99, 1.0, smoothstep(0.1, 0.27, share))
        * mix(1.0, 0.82, smoothstep(0.27, 0.85, share));
    let color = vec4<f32>(vec3<f32>(bright), 0.8 * (1.0 - share * share));
    return facing(vec2<f32>(seen.shape.x * width), 0.0, uv, seen.color * color);
}

/// Shows the balls of dust behind someone who slides.
fn ball(seen: Seen, uv: vec2<f32>) -> Drawn {
    let share = seen.share;
    let large = smoothstep(0.0, 0.033, share) * (1.0 - smoothstep(0.033, 1.0, share)) * 3.0;
    let small = smoothstep(0.0, 0.077, share) * (1.0 - smoothstep(0.077, 1.0, share)) * 1.46;
    let size = vec2<f32>(seen.shape.x * mix(small, large, seen.shape.y));
    let shown = 1.0 - smoothstep(0.48, 1.0, share);
    return facing(size, 0.0, uv, seen.color * vec4<f32>(1.0, 1.0, 1.0, shown));
}

/// Returns a white ball that is darker where it is turned away from the sun.
fn round_picture(uv: vec2<f32>) -> vec4<f32> {
    let side = vec2<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0);
    let outside = length(side);
    let ahead = sqrt(max(1.0 - outside * outside, 0.0));
    let normal = (view.world_from_view * vec4<f32>(side, ahead, 0.0)).xyz;
    var shade = 1.0;
    if lights.n_directional_lights > 0u {
        shade = 0.75 + 0.25 * dot(normal, lights.directional_lights[0].direction_to_light);
    }
    return vec4<f32>(vec3<f32>(shade), 1.0 - smoothstep(1.0 - fwidth(outside), 1.0, outside));
}

/// Returns a color in the light of the map.
fn lit(color: vec4<f32>, pixel: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(color.rgb * light_at(position_ndc_to_world(frag_coord_to_ndc(pixel))), color.a);
}

/// Returns a color behind the haze, or nothing where something solid hides it.
///
/// Water writes its depth but hides nothing in the game, so only the prepass counts.
fn in_air(color: vec4<f32>, pixel: vec4<f32>, haze: texture_3d<f32>, haze_sampler: sampler) -> vec4<f32> {
    if pixel.z < depth_behind(pixel.xy) {
        return vec4<f32>(0.0);
    }
    let on_view = (pixel.xy - view.viewport.xy) / view.viewport.zw;
    let ahead = -depth_ndc_to_view_z(pixel.z) / INCH;
    let there = haze_until(haze, haze_sampler, on_view, ahead);
    return vec4<f32>(behind_haze(min(color.rgb, vec3<f32>(BRIGHTEST)), there), color.a);
}
