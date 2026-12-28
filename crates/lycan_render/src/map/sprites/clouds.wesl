//! Shows clouds, which are flat and very large (`sprite_ps.shader`).
//!
//! One square on the whole view shows all of them, because most of them are behind others.

import bevy_pbr::render::mesh_view_bindings::{globals, view};
import bevy_pbr::render::view_transformations::{
    depth_ndc_to_view_z, direction_view_to_world, position_ndc_to_view, uv_to_ndc,
};
import lycan_render::map::haze::haze::{behind_haze, haze_until};
import lycan_render::map::materials::behind::depth_behind;
import lycan_render::map::materials::units::INCH;

/// Is a cloud in inches with z up.
struct Cloud {
    place: vec3<f32>,
    speed: f32,
    /// Is the direction to its right, divided by its width.
    right: vec2<f32>,
    shade: f32,
    born: f32,
    life: f32,
}

struct Look {
    colors: array<vec4<f32>, 2>,
    clouds: array<Cloud, CLOUDS>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> look: Look;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var picture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var picture_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var haze: texture_3d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var haze_sampler: sampler;

/// Are the most clouds that there can be and how high the lowest are, as in `clouds.rs`.
const CLOUDS: u32 = 50u;
const LOWEST: f32 = 12440.0;
/// Is after how many seconds the clock starts again.
const HOUR: f32 = 3600.0;
/// Is how much of its life a cloud takes to appear, and as long to vanish.
const FADE: f32 = 0.3;
/// Is how many inches in front of something a cloud hides it completely (`DepthFeather`).
const FEATHER: f32 = 100000.0;
/// Is the share of light that nobody misses, so that no cloud behind it matters.
const NOTHING: f32 = 0.004;

@vertex
fn vertex(@location(0) corner: vec3<f32>) -> @builtin(position) vec4<f32> {
    // The square is in front of everything, because each cloud looks for what is behind it.
    return vec4<f32>(corner.xy * 2.0, 1.0, 1.0);
}

/// Returns a way on the plane of a cloud as one on its picture, which is twice as high as wide.
fn on_picture(way: vec2<f32>, right: vec2<f32>) -> vec2<f32> {
    return vec2<f32>(dot(way, right), dot(way, vec2<f32>(-right.y, right.x)) * 0.5);
}

@fragment
fn fragment(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let on_view = (position.xy - view.viewport.xy) / view.viewport.zw;
    let ray = position_ndc_to_view(vec3<f32>(uv_to_ndc(on_view), 1.0));
    let upward = direction_view_to_world(ray);
    // Are how far one gets to the side, ahead and in total for each inch upward.
    let aside = vec2<f32>(upward.x, -upward.z) / upward.y;
    let ahead = -ray.z / upward.y;
    let total = length(ray) / upward.y;
    let aside_right = dpdx(aside);
    let aside_down = dpdy(aside);
    let eye = vec3<f32>(view.world_position.x, -view.world_position.z, view.world_position.y) / INCH;
    // Is how high above the camera something is that hides all clouds behind it.
    let behind = -depth_ndc_to_view_z(depth_behind(position.xy)) / INCH / ahead;
    if upward.y <= 0.0 || eye.z + behind <= LOWEST {
        return vec4<f32>(0.0);
    }
    var color = vec3<f32>(0.0);
    var left = 1.0;
    // The last one is in front of all others.
    for (var i = CLOUDS; i > 0u && left > NOTHING; i--) {
        let cloud = look.clouds[i - 1u];
        let age = (globals.time - cloud.born + HOUR) % HOUR;
        let above = cloud.place.z - eye.z;
        // From above, clouds would only hide the map.
        if age >= cloud.life || above <= 0.0 || above >= behind {
            continue;
        }
        let way = eye.xy + aside * above - cloud.place.xy - vec2<f32>(cloud.speed * age, 0.0);
        let uv = on_picture(way, cloud.right) + 0.5;
        if any(uv != saturate(uv)) {
            continue;
        }
        let right = on_picture(aside_right * above, cloud.right);
        let down = on_picture(aside_down * above, cloud.right);
        let here = textureSampleGrad(picture, picture_sampler, uv, right, down);
        let share = age / cloud.life;
        let shown = smoothstep(0.0, FADE, share) * (1.0 - smoothstep(1.0 - FADE, 1.0, share));
        let alpha = here.a * shown * saturate((behind - above) * total / FEATHER);
        if alpha <= 0.0 {
            continue;
        }
        let there = haze_until(haze, haze_sampler, on_view, ahead * above);
        let tint = mix(look.colors[0], look.colors[1], cloud.shade).rgb;
        color += left * alpha * behind_haze(here.rgb * tint, there);
        left *= 1.0 - alpha;
    }
    return vec4<f32>(color / max(1.0 - left, 1e-6), 1.0 - left);
}
