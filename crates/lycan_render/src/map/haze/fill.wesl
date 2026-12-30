//! Fills the picture of the haze.
//!
//! These are `cs_volumetric_fog.shader` and `fog.slangh` of the game, whose names are in the comments.
//! The game looks at one place of each cell in a frame and blends about 20 frames.
//! Here each frame looks at several places that never change, so that nothing flickers.

@if(ENVIRONMENT_MAP && MULTIPLE_LIGHT_PROBES_IN_ARRAY)
import lycan_render::map::materials::probes::surroundings;
import bevy_pbr::render::{
    mesh_view_bindings::{lights, view},
    shadow_sampling::sample_shadow_map_hardware,
    shadows::{get_cascade_index, world_to_directional_light_local},
    view_transformations::position_ndc_to_world,
};
import bevy_render::maths::PI;
import lycan_render::map::haze::haze::{NEAR_LAYERS, NEAREST, far_ahead, near_ahead};
import lycan_render::map::haze::look::{Haze, hidden_at, on_sky};
import lycan_render::map::materials::units::INCH;

@group(2) @binding(0) var<uniform> haze: Haze;
@group(2) @binding(1) var sky: texture_cube<f32>;
@group(2) @binding(2) var smooth_sampler: sampler;
@group(2) @binding(3) var picture: texture_storage_3d<rgba16float, write>;

/// Is how much of the light an inch of the densest mist holds back (`g_flScattering`).
const DENSITY: f32 = 0.0022;
/// Is over how many inches mist begins in front of the camera (`g_vFogFadeInScaleBias`).
const FADE: f32 = 192.0;
/// Is how much of the light goes straight on (`g_flAnisotropy`).
const FORWARD: f32 = 0.8;
/// Is at how many places in each cell the sun is looked for.
const PLACES: u32 = 4u;
/// Are the steps between them across the view, which spread them evenly (`g_vJitterOffset`).
const STEP: vec2<f32> = vec2<f32>(0.7548777, 0.5698403);
/// Are how far ahead the ball with the sharpest shadows is and its radius, as in `light.rs`.
const BALL_AHEAD: f32 = 258.0;
const BALL_RADIUS: f32 = 1054.0;
/// Is how many inches away from the camera mist has the last shadows.
const LAST_SHADOWS: f32 = 3044.0;
/// Is how far away the sky is in inches, for the haze in front of it.
const SKY: f32 = 100000.0;
/// Is over how many inches plain haze blurs the sky, which starts out as blurred as it can be.
const PLAIN_BLUR: f32 = 2000.0;
/// Is how fast the glow of plain haze gets darker away from the sun (`SunLobe`).
const LOBE: f32 = 3.248;
/// Is a depth that everything has which is not too far away to throw a shadow in the ball.
const HIGHEST: f32 = 0.99999;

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

/// Returns the way through a place on the view, on which everything gets a meter farther ahead.
fn sight_through(on_view: vec2<f32>) -> vec3<f32> {
    let there = position_ndc_to_world(vec3<f32>(on_view.x * 2.0 - 1.0, 1.0 - on_view.y * 2.0, 0.5));
    return (there - view.world_position) / -(view.view_from_world * vec4<f32>(there, 1.0)).z;
}

/// Returns 0 in a ball with a radius in inches and 1 outside, with a soft edge as in the game.
fn outside(place: vec3<f32>, middle: vec3<f32>, radius: f32) -> f32 {
    let away = (place - middle) / (radius * INCH);
    return smoothstep(0.81, 1.0, dot(away, away));
}

/// Returns how much of the sun gets to a place that is so many meters ahead.
fn sun_at(place: vec3<f32>, ahead: f32) -> f32 {
    let far = outside(place, view.world_position, LAST_SHADOWS);
    let part = get_cascade_index(0u, -ahead);
    let in_part = world_to_directional_light_local(0u, part, vec4<f32>(place, 1.0));
    if far >= 1.0 || in_part.w == 0.0 {
        return 1.0;
    }
    let layer = i32(lights.directional_lights[0].depth_texture_base_index + part);
    var sun = sample_shadow_map_hardware(in_part.xy, in_part.z, layer);
    if part == 0u {
        // The game does not know what is too far away, so only the shadow of the rest counts.
        let known = 1.0 + sun - sample_shadow_map_hardware(in_part.xy, HIGHEST, layer);
        let ball = view.world_position - view.world_from_view[2].xyz * BALL_AHEAD * INCH;
        sun = mix(known, sun, outside(place, ball, BALL_RADIUS));
    }
    return mix(sun, 1.0, far);
}

/// Returns how much of a cell between two distances in meters is in the sun.
fn sun_in(cell: vec3<u32>, size: vec2<f32>, begin: f32, end: f32) -> f32 {
    var sum = 0.0;
    for (var i = 0u; i < PLACES; i++) {
        // Each layer looks at other places, which add up along the way.
        let place = fract(f32(cell.z * PLACES + i) * STEP);
        let sight = sight_through((vec2<f32>(cell.xy) + place) / size);
        let ahead = mix(begin, end, (f32(i) + 0.5) / f32(PLACES));
        sum += sqrt(sun_at(view.world_position + sight * ahead, ahead));
    }
    return sum / f32(PLACES);
}

/// Returns the light that comes from around a place.
fn around(place: vec3<f32>) -> vec3<f32> {
    @if(ENVIRONMENT_MAP && MULTIPLE_LIGHT_PROBES_IN_ARRAY)
    return surroundings(place) * haze.mist;
    @else
    return vec3<f32>(0.0);
}

/// Returns the color of the haze that hides what is far away, and how much it hides (`Calculate`).
///
/// The game blends all values of two hazes, of which one is plain.
fn far_haze(direction: vec3<f32>, toward_sun: f32, distance: f32) -> vec4<f32> {
    let range = mix(vec2<f32>(haze.start, haze.end), vec2<f32>(0.0, PLAIN_BLUR), haze.plain);
    let blur = mix(haze.blur, vec2<f32>(1.0, 0.0), haze.plain);
    let share = saturate((distance - range.x) / max(range.y - range.x, 0.001));
    let level = mix(blur.x, blur.y, share) * f32(textureNumLevels(sky) - 1u);
    let color = textureSampleLevel(sky, smooth_sampler, on_sky(direction), level).rgb;
    let glow = haze.glow * haze.plain * pow(1.0 + LOBE * (1.0 - toward_sun), -1.5);
    let hidden = hidden_at(distance, vec3<f32>(haze.start, haze.end, haze.falloff));
    return vec4<f32>(mix(color, vec3<f32>(1.0), haze.plain) * haze.tint + glow, hidden);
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
    let across = vec2<f32>(size.xy);
    let sight = sight_through((vec2<f32>(id.xy) + 0.5) / across);
    let direction = normalize(sight);
    let stretch = length(sight);
    let toward_sun = dot(direction, lights.directional_lights[0].direction_to_light);
    let phase = scattered(toward_sun);

    var light = vec3<f32>(0.0);
    var thickness = 0.0;
    var before = 0.0;
    for (var i = 0u; i < size.z; i++) {
        var ahead: f32;
        if i < NEAR_LAYERS {
            ahead = near_ahead(f32(i) + 0.5);
            let begin = near_ahead(max(f32(i) - 0.5, 0.0));
            let place = view.world_position + sight * mix(begin, ahead, 0.5) * INCH;
            let faded = saturate((ahead - NEAREST) / FADE);
            let amount = mist(place) * DENSITY * stretch * (ahead - before) * faded;
            if amount > 0.0 {
                let sunny = sun_in(vec3<u32>(id.xy, i), across, begin * INCH, ahead * INCH);
                let dim = around(place);
                // The game averages the square root of the light, which makes shafts narrower.
                let root = mix(sqrt(dim), sqrt(haze.sun * phase + dim), sunny);
                light += exp(-thickness) * root * root * amount;
                thickness += amount;
            }
            before = ahead;
        } else {
            let first = NEAR_LAYERS - 1u;
            ahead = far_ahead(f32(i - first), f32(size.z - 1u - NEAR_LAYERS));
        }
        // The game puts mist in front of the other haze, which covers only a part of the sky.
        let is_sky = i == size.z - 1u;
        let far = far_haze(direction, toward_sun, select(ahead * stretch, SKY, is_sky));
        let hidden = far.a * select(1.0, haze.on_sky, is_sky);
        let left = exp(-thickness);
        let shown = vec4<f32>(light + left * hidden * far.rgb, left * (1.0 - hidden));
        textureStore(picture, vec3<u32>(id.xy, i), shown);
    }
}
