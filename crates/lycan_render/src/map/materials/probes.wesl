//! Finds what surfaces and mist get from the pictures that the game baked (`env_map.slangh`).
//!
//! `probes.rs` gives each probe the low corner of its box as `falloff` and the high one as `parallax_correction_bounds`.
//! The whole part of `intensity` is its rank, and the rest is how far it fades out.

import bevy_pbr::render::mesh_view_bindings::{
    environment_map_sampler, light_probes, specular_environment_maps,
};
import lycan_render::map::materials::units::INCH;

/// Returns a place or a direction as the probe sees it, depending on the last number.
fn seen(probe: i32, at: vec4<f32>) -> vec3<f32> {
    return at * light_probes.reflection_probes[probe].light_from_world_transposed;
}

/// Returns how much a probe covers of a place from 0 to 1 (`EnvMapBlend`).
fn covered(probe: i32, place: vec3<f32>) -> f32 {
    let at = seen(probe, vec4<f32>(place, 1.0));
    let low = light_probes.reflection_probes[probe].falloff;
    let high = light_probes.reflection_probes[probe].parallax_correction_bounds;
    let fade = fract(light_probes.reflection_probes[probe].intensity);
    let sides = min(at - low, high - at);
    let inside = min(sides.x, min(sides.y, sides.z));
    return saturate((inside + fade) / max(fade, 1e-6));
}

/// Returns the light that a probe has for a surface.
fn picture(probe: i32, place: vec3<f32>, normal: vec3<f32>, to_eye: vec3<f32>, roughness: f32) -> vec3<f32> {
    let low = light_probes.reflection_probes[probe].falloff;
    let high = light_probes.reflection_probes[probe].parallax_correction_bounds;
    let number = light_probes.reflection_probes[probe].cubemap_index;
    let at = seen(probe, vec4<f32>(place, 1.0));
    let start = clamp(at, low, high);
    let ray = seen(probe, vec4<f32>(reflect(-to_eye, normal), 0.0));
    // A ray along a side never leaves through it (`CubeMapBoxProjection`).
    let ends = select(vec3<f32>(1e30), max((high - start) / ray, (low - start) / ray), ray != vec3<f32>(0.0));
    let hit = start + ray * min(ends.x, min(ends.y, ends.z));

    // What is near is reflected more sharply (`EnvMapSpecularLevel`).
    let steps = f32(textureNumLevels(specular_environment_maps[number]));
    let blur = sqrt(roughness);
    let near = log2(clamp(distance(hit, at) / length(hit), exp2(-steps), 1.0)) / steps;
    let level = mix(saturate(blur + near), blur, roughness * roughness);
    let away = normalize(seen(probe, vec4<f32>(normal, 0.0)));
    // The game mixes a direction with a place in inches, so only the roughest surfaces turn to their normal.
    let inch = length(seen(probe, vec4<f32>(0.0, INCH, 0.0, 0.0)));
    let direction = normalize(mix(hit / inch, away, level));
    return textureSampleLevel(
        specular_environment_maps[number],
        environment_map_sampler,
        direction,
        level * steps,
    ).rgb;
}

/// Returns how much of the light at a place comes from a probe, after those with a lower rank.
///
/// What all of them leave is black, because one without a picture is behind everything.
fn share(probe: i32, place: vec3<f32>) -> f32 {
    // The camera has the black picture.
    if light_probes.reflection_probes[probe].cubemap_index == light_probes.view_cubemap_index {
        return 0.0;
    }
    let own = covered(probe, place);
    if own <= 0.0 {
        return 0.0;
    }
    let rank = floor(light_probes.reflection_probes[probe].intensity);
    var before = 0.0;
    for (var i = 0; i < light_probes.reflection_probe_count; i++) {
        if floor(light_probes.reflection_probes[i].intensity) < rank {
            before += covered(i, place);
        }
    }
    return saturate(1.0 - before) * min(before + own, 1.0);
}

/// Returns the light that mist gets from all around it (`IndirectLightingFromIBL`).
fn surroundings(place: vec3<f32>) -> vec3<f32> {
    var light = vec3<f32>(0.0);
    for (var i = 0; i < light_probes.reflection_probe_count; i++) {
        let part = share(i, place);
        if part > 0.0 {
            let number = light_probes.reflection_probes[i].cubemap_index;
            let last = f32(textureNumLevels(specular_environment_maps[number]) - 1u);
            let direction = seen(i, vec4<f32>(place, 1.0));
            light += part * textureSampleLevel(
                specular_environment_maps[number],
                environment_map_sampler,
                direction,
                last,
            ).rgb;
        }
    }
    return light;
}

/// Returns the light that a surface reflects, which is none where no probe has a picture.
fn reflection(place: vec3<f32>, normal: vec3<f32>, to_eye: vec3<f32>, roughness: f32) -> vec3<f32> {
    var light = vec3<f32>(0.0);
    for (var i = 0; i < light_probes.reflection_probe_count; i++) {
        let part = share(i, place);
        if part > 0.0 {
            light += picture(i, place, normal, to_eye, roughness) * part;
        }
    }
    return light;
}
