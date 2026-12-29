//! Finds shadows of what is too thin or too close for the shadows of the sun.
//!
//! This is `bend_sss_gpu.slangh` of the game, which follows the light through the depth of the picture.

import bevy_pbr::render::mesh_view_bindings::view;
@if(DEPTH_PREPASS && !MULTISAMPLED)
import bevy_pbr::render::mesh_view_bindings::depth_prepass_texture;
import lycan_render::map::materials::units::INCH;

/// Is how many pixels toward the sun can throw a shadow.
const REACH: i32 = 60;
/// Is how many of the first ones throw a full shadow alone, because others only do so in groups of four.
const HARD: i32 = 4;
/// Is how many of the last ones throw less and less of it.
const FADING: i32 = 8;
/// Is how far behind its front something still throws a shadow.
const THICKNESS: f32 = 2.0 * INCH;
/// Is how much two depths can differ on the same surface.
const EDGE: f32 = 0.02;
/// Is how sharp these shadows are for the softness that the sun of the game has.
const CONTRAST: f32 = 2.6;
/// Are how large a pixel is where these shadows begin to vanish, and where none are left.
const FADE_FROM: f32 = 0.75 * INCH;
const FADE_TO: f32 = 1.5 * INCH;

@if(DEPTH_PREPASS && !MULTISAMPLED) {
/// Returns the depth at a pixel, where nothing is outside of the picture.
fn depth_at(pixel: vec2<f32>, size: vec2<f32>) -> f32 {
    if any(pixel < vec2<f32>(0.0)) || any(pixel >= size) {
        return 0.0;
    }
    return textureLoad(depth_prepass_texture, vec2<i32>(pixel), 0);
}

/// Returns the depth between two pixels, unless an edge is there.
fn depth_between(at: vec2<f32>, minor: vec2<f32>, size: vec2<f32>) -> f32 {
    let aside = fract(dot(at, minor)) - 0.5;
    let here = depth_at(at, size);
    let next = depth_at(at + minor * select(-1.0, 1.0, aside > 0.0), size);
    let is_edge = abs(here - next) > here * EDGE;
    return mix(here, next, select(abs(aside), 0.0, is_edge));
}

/// Returns how much light of the sun arrives at what is in front at a pixel, from 0 to 1.
fn sun_past_contact(pixel: vec2<f32>, to_sun: vec3<f32>) -> f32 {
    let size = vec2<f32>(textureDimensions(depth_prepass_texture));
    let start = depth_at(pixel, size);
    // Rays of the sun only meet in one place of the picture if it has a perspective.
    if start <= 0.0 || start >= 1.0 || view.clip_from_view[3].w == 1.0 {
        return 1.0;
    }
    let away = view.clip_from_view[3].z / start;
    let pixel_size = 2.0 * away / (size.y * view.clip_from_view[1].y);
    let faded = saturate((pixel_size - FADE_FROM) / (FADE_TO - FADE_FROM));
    if faded >= 1.0 {
        return 1.0;
    }

    let sun = view.clip_from_world * vec4<f32>(to_sun, 0.0);
    let side = select(-1.0, 1.0, sun.w >= 0.0);
    let least = max(0.000128, max(abs(sun.x) * size.x, abs(sun.y) * size.y) / 262144.0);
    let middle = (sun.xy / (side * max(abs(sun.w), least)) * vec2<f32>(0.5, -0.5) + 0.5) * size;
    let from_sun = pixel - middle;
    let is_wide = abs(from_sun.x) > abs(from_sun.y);
    let distance = max(max(abs(from_sun.x), abs(from_sun.y)), 1e-3);
    // The place of the sun in the picture is ahead of the camera, or else where its light goes.
    let step = from_sun / distance * -side;
    let minor = select(vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0), is_wide);

    // All rays are parallel once their depth is divided by the distance to the sun in the picture.
    let window = max(
        away * (away - THICKNESS) / (view.clip_from_view[3].z * THICKNESS),
        1.0 / (1.0 - start),
    );
    let scale = min((distance - side) / start, window) * distance;
    let begin = start / distance * scale + 1.0;
    var hard = 1.0;
    var soft = vec4<f32>(1.0);
    for (var i = 0; i < REACH; i++) {
        let further = f32(i + 1);
        let left = distance - side * further;
        if left <= 0.0 {
            break;
        }
        let there = depth_between(pixel + step * further, minor, size) / left;
        let gap = saturate(abs(begin - there * scale));
        if i < HARD {
            hard = min(hard, gap);
        } else {
            let fade = f32(max(i + 1 - (REACH - FADING), 0)) * 0.75 / f32(FADING + 1);
            soft[i & 3] = min(soft[i & 3], gap + fade);
        }
    }
    let lit = min(
        saturate(hard * CONTRAST + 1.0 - CONTRAST),
        dot(saturate(soft * CONTRAST + 1.0 - CONTRAST), vec4<f32>(0.25)),
    );
    return mix(lit, 1.0, faded);
}
} @else {
/// Returns that all light arrives, because nothing knows the depth of the picture.
fn sun_past_contact(pixel: vec2<f32>, to_sun: vec3<f32>) -> f32 {
    return 1.0;
}
}
