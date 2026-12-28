//! Fills the picture of the haze.
//!
//! These are `cs_volumetric_fog.shader` and `fog.slangh` of the game, whose names are in the comments.
//! The game blends frames while its camera moves, but here only the picture of a camera that rests is averaged.

import bevy_pbr::render::{
    mesh_view_bindings::{lights, view},
    shadows::fetch_directional_shadow,
    view_transformations::position_ndc_to_world,
};
import bevy_render::maths::PI;
import lycan_render::map::haze::haze::{NEAR_LAYERS, NEAREST, far_ahead, near_ahead};
import lycan_render::map::haze::look::{Haze, on_sky};
import lycan_render::map::materials::units::INCH;

@group(1) @binding(0) var<uniform> haze: Haze;
@group(1) @binding(1) var sky: texture_cube<f32>;
@group(1) @binding(2) var smooth_sampler: sampler;
@group(1) @binding(3) var picture: texture_storage_3d<rgba16float, write>;

/// Is how much of the light an inch of the densest mist holds back (`g_flScattering`).
const DENSITY: f32 = 0.0022;
/// Is over how many inches mist begins in front of the camera (`g_vFogFadeInScaleBias`).
const FADE: f32 = 192.0;
/// Is how much of the light goes straight on (`g_flAnisotropy`).
const FORWARD: f32 = 0.8;

/// Returns how much of the light goes on in a direction (`GetPhaseFunction`).
fn scattered(toward_sun: f32) -> f32 {
    let square = FORWARD * FORWARD;
    return (1.0 - square) / pow(abs(1.0 + square - 2.0 * FORWARD * toward_sun), 1.5) / (4.0 * PI);
}

/// Returns how dense the mist is somewhere (`GetContributionInBoundingVolumes`).
fn mist(place: vec3<f32>) -> f32 {
    let on_map = vec3<f32>(place.x, -place.z, place.y) / INCH;
    let from_middle = abs((on_map - haze.low) / (haze.high - haze.low) * 2.0 - 1.0);
    let edge = max(max(from_middle.x, from_middle.y), from_middle.z);
    return saturate((1.0 - edge) * haze.strength);
}

/// Returns the color of the haze that hides what is far away, and how much it hides (`Calculate`).
fn far_haze(direction: vec3<f32>, distance: f32) -> vec4<f32> {
    let share = saturate((distance - haze.start) / max(haze.end - haze.start, 0.001));
    let level = mix(haze.blur.x, haze.blur.y, share) * f32(textureNumLevels(sky) - 1u);
    let color = textureSampleLevel(sky, smooth_sampler, on_sky(direction), level).rgb;
    return vec4<f32>(color * haze.tint, pow(share, haze.falloff));
}

@compute @workgroup_size(8, 8, 1)
fn fill(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(picture);
    if any(id.xy >= size.xy) {
        return;
    }
    if haze.strength <= 0.0 && haze.end <= 0.0 {
        for (var i = 0u; i < size.z; i++) {
            textureStore(picture, vec3<u32>(id.xy, i), vec4<f32>(0.0, 0.0, 0.0, 1.0));
        }
        return;
    }
    let on_view = (vec2<f32>(id.xy) + 0.5 + haze.aside.xy) / vec2<f32>(size.xy);
    let there = position_ndc_to_world(vec3<f32>(on_view.x * 2.0 - 1.0, 1.0 - on_view.y * 2.0, 0.5));
    let away = there - view.world_position;
    // Along this, everything gets a meter farther ahead.
    let sight = away / -(view.view_from_world * vec4<f32>(there, 1.0)).z;
    let direction = normalize(sight);
    let stretch = length(sight);
    let phase = scattered(dot(direction, lights.directional_lights[0].direction_to_light));

    var light = vec3<f32>(0.0);
    var thickness = 0.0;
    var before = 0.0;
    for (var i = 0u; i < size.z; i++) {
        var ahead: f32;
        if i < NEAR_LAYERS {
            ahead = near_ahead(f32(i) + 0.5);
            let begin = near_ahead(max(f32(i) - 0.5, 0.0));
            let looked = mix(ahead, begin, 0.5 + haze.aside.z) * INCH;
            let place = view.world_position + sight * looked;
            let faded = saturate((ahead - NEAREST) / FADE);
            let amount = mist(place) * DENSITY * stretch * (ahead - before) * faded;
            if amount > 0.0 {
                let sun = fetch_directional_shadow(
                    0u, vec4<f32>(place, 1.0), vec3<f32>(0.0), -looked, vec2<f32>(id.xy));
                light += exp(-thickness) * haze.sun * phase * sun * amount;
                thickness += amount;
            }
            before = ahead;
        } else {
            let first = NEAR_LAYERS - 1u;
            ahead = far_ahead(f32(i - first), f32(size.z - 1u - NEAR_LAYERS));
        }
        // The game puts mist in front of the other haze, which never covers the sky.
        let is_sky = i == size.z - 1u;
        let far = far_haze(direction, ahead * stretch);
        let hidden = select(far.a, 0.0, is_sky || haze.end <= 0.0);
        let left = exp(-thickness);
        let shown = vec4<f32>(light + left * hidden * far.rgb, left * (1.0 - hidden));
        textureStore(picture, vec3<u32>(id.xy, i), shown);
    }
}
