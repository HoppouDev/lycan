//! Tells where the sun shines.
//!
//! These are `directional_light_shadow.slangh` and `shadow_filtering.slangh` of the game, and `cascades.rs` makes the parts.

import bevy_pbr::render::{
    mesh_view_bindings::{directional_shadow_textures, lights, view},
    shadow_sampling::sample_shadow_map_hardware,
    shadows::{fetch_directional_shadow, get_cascade_index, world_to_directional_light_local},
};

/// Is how hard the edges of shadows of the sun are (`ShadowHardness`).
const HARDNESS: f32 = 0.226;
/// Is how much of its picture the last part fills, as in `cascades.rs`.
const FILLED: f32 = 0.875;
/// Is where a part begins to fade into the next one, as a share of its squared radius.
const FADE: f32 = 0.81;
/// Is how much closer to the sun a surface counts than it is, which keeps it from shading itself.
const BIAS: f32 = 0.0005;
/// Is how many pixels at the edge of a part are not used.
const EDGE: f32 = 8.0;

/// Returns whether shadows reach everywhere, which the game never lets them do.
fn is_whole() -> bool {
    return lights.directional_lights[0].cascades_overlap_proportion > 0.0;
}

/// Returns how soft edges are, from 0 to 3.
fn softness() -> u32 {
    return u32(lights.directional_lights[0].shadow_depth_bias + 0.5);
}

/// Returns whether shadows in the depth of the picture also count, which the lowest level leaves out.
fn has_contact_shadows() -> bool {
    @if(SHADOW_FILTER_METHOD_HARDWARE_2X2)
    return false;
    // From above, all rays of the sun are parallel, and the picture of these shadows has nothing.
    return view.clip_from_view[3].w != 1.0 && (is_whole() || softness() > 0u);
}

/// Returns how long the rows for the width and the depth of a part are.
fn scale_of(part: u32) -> vec2<f32> {
    let clip = transpose(lights.directional_lights[0].cascades[part].clip_from_world);
    return vec2<f32>(length(clip[0].xyz), length(clip[2].xyz));
}

/// Returns how much light comes past everything in the picture of a part.
fn light_in(part: u32, place: vec3<f32>, normal: vec3<f32>, soft: u32) -> f32 {
    let sun = &lights.directional_lights[0];
    let taps = i32(soft) + 1;
    let blur = f32(max(soft, 1u)) * 1.5;
    let hard = select(1.0 + HARDNESS * (blur - 1.0), 1.0 + 4.0 * HARDNESS, part == 0u);
    let kernel = select(f32(taps), 0.0, soft == 0u);
    let aside = normal * (*sun).cascades[part].texel_size * (kernel / hard + 1.0);
    let at = (*sun).cascades[part].clip_from_world * vec4<f32>(place + aside, 1.0);
    let scale = scale_of(part);
    let first = scale_of(0u);
    let depth = saturate(at.z + BIAS * (scale.y / scale.x) / (first.y / first.x));
    let uv = at.xy * vec2<f32>(0.5, -0.5) + 0.5;
    let layer = i32((*sun).depth_texture_base_index + part);
    if soft == 0u {
        return sharpened(sample_shadow_map_hardware(uv, depth, layer), hard);
    }
    // Each tap blends four pixels, which together have the weights of a tent.
    let side = f32(textureDimensions(directional_shadow_textures).x);
    let pixel = uv * side - 0.5;
    let base = floor(pixel);
    let phase = pixel - base;
    let count = f32(taps);
    var sum = 0.0;
    for (var i = 0; i < taps; i++) {
        for (var j = 0; j < taps; j++) {
            let corner = vec2<f32>(f32(2 * i + 1 - taps), f32(2 * j + 1 - taps));
            let near = count - abs(corner - phase);
            let next = count - abs(corner + 1.0 - phase);
            let weight = near + next;
            let tap = (base + corner + 0.5 + next / weight) / side;
            sum += weight.x * weight.y * sample_shadow_map_hardware(tap, depth, layer);
        }
    }
    return sharpened(sum / (count * count * count * count), hard);
}

fn sharpened(light: f32, hard: f32) -> f32 {
    return saturate((light - 0.5) * hard + 0.5);
}

/// Returns how far a place is from the middle of a part, squared, where 1 is at its edge.
fn away_in(part: u32, place: vec3<f32>) -> f32 {
    let scale = scale_of(part);
    if part > 0u && part + 1u == lights.directional_lights[0].num_cascades {
        let away = (place - view.world_position) * scale.x / FILLED;
        return dot(away, away);
    }
    let at = (lights.directional_lights[0].cascades[part].clip_from_world * vec4<f32>(place, 1.0)).xyz;
    let side = f32(textureDimensions(directional_shadow_textures).x);
    let most = 1.0 - EDGE / side;
    // The end of its depth is as far from the middle as its sides.
    let along = at.z * scale.x / scale.y - 1.0;
    return (dot(at.xy, at.xy) + along * along) / (most * most);
}

/// Returns how much of the sun arrives somewhere, which is all of it beyond the last part.
fn sun_past(place: vec3<f32>, normal: vec3<f32>, soft: u32) -> f32 {
    var light = 0.0;
    var left = 1.0;
    for (var part = 0u; part < lights.directional_lights[0].num_cascades; part++) {
        let away = away_in(part, place);
        if away >= 1.0 {
            continue;
        }
        let faded = smoothstep(FADE, 1.0, away);
        light += left * (1.0 - faded) * light_in(part, place, normal, soft);
        left *= faded;
        if left <= 0.0 {
            break;
        }
    }
    return light + left;
}

/// Returns how much of the sun arrives at a surface at the lowest level, which has a single part.
@if(SHADOW_FILTER_METHOD_HARDWARE_2X2)
fn lowest_sun(place: vec3<f32>, normal: vec3<f32>) -> f32 {
    let away = away_in(0u, place);
    if away >= 1.0 {
        return 1.0;
    }
    return mix(light_in(0u, place, normal, 0u), 1.0, smoothstep(FADE, 1.0, away));
}

/// Returns how much of the sun arrives at a surface that is this far ahead in meters, below 0.
fn sun_on(place: vec3<f32>, normal: vec3<f32>, ahead: f32, pixel: vec2<f32>) -> f32 {
    // The camera of the map only has this filter at the lowest level, which spares a shader for all levels.
    @if(SHADOW_FILTER_METHOD_HARDWARE_2X2)
    return lowest_sun(place, normal);
    if is_whole() {
        return fetch_directional_shadow(0u, vec4<f32>(place, 1.0), normal, ahead, pixel);
    }
    return sun_past(place, normal, softness());
}

/// Returns how much of the sun arrives in the air, which has no edges that need to be soft.
fn sun_in(place: vec3<f32>, ahead: f32) -> f32 {
    if !is_whole() {
        return sun_past(place, vec3<f32>(0.0), 0u);
    }
    let part = get_cascade_index(0u, ahead);
    if part >= lights.directional_lights[0].num_cascades {
        return 1.0;
    }
    let at = world_to_directional_light_local(0u, part, vec4<f32>(place, 1.0));
    if at.w == 0.0 {
        return 1.0;
    }
    let layer = i32(lights.directional_lights[0].depth_texture_base_index + part);
    return sample_shadow_map_hardware(at.xy, at.z, layer);
}
