//! Shows clouds, which are flat and very large (`sprite_ps.shader`).

import bevy_pbr::render::mesh_view_bindings::{globals, view};
import bevy_pbr::render::view_transformations::{
    depth_ndc_to_view_z, position_ndc_to_world, position_world_to_clip, uv_to_ndc,
};
import bevy_render::maths::PI;
import lycan_render::map::haze::haze::{behind_haze, haze_until};
import lycan_render::map::materials::behind::depth_behind;
import lycan_render::map::materials::units::INCH;

/// Is a cloud in inches with z up.
struct Cloud {
    place: vec3<f32>,
    turn: f32,
    width: f32,
    speed: f32,
    shade: f32,
    born: f32,
    life: f32,
}

struct Look {
    colors: array<vec4<f32>, 2>,
    clouds: array<Cloud, 64>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> look: Look;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var picture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var picture_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var haze: texture_3d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var haze_sampler: sampler;

/// Is after how many seconds the clock starts again.
const HOUR: f32 = 3600.0;
/// Is how much of its life a cloud takes to appear, and as long to vanish.
const FADE: f32 = 0.3;
/// Is how many inches in front of something a cloud hides it completely (`DepthFeather`).
const FEATHER: f32 = 100000.0;

struct Corner {
    @builtin(position) position: vec4<f32>,
    @location(0) place: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) @interpolate(flat) color: vec4<f32>,
}

@vertex
fn vertex(@location(0) corner: vec3<f32>) -> Corner {
    let cloud = look.clouds[u32(corner.z)];
    let age = (globals.time - cloud.born + HOUR) % HOUR;
    let share = age / max(cloud.life, 0.001);
    let is_there = cloud.life > 0.0 && share < 1.0;
    let aside = corner.xy * cloud.width * vec2<f32>(1.0, 2.0);
    let turn = vec2<f32>(cos(cloud.turn), sin(cloud.turn));
    let turned = vec2<f32>(aside.x * turn.x - aside.y * turn.y, aside.x * turn.y + aside.y * turn.x);
    let place = cloud.place + vec3<f32>(turned + vec2<f32>(cloud.speed * age, 0.0), 0.0);
    let on_view = vec3<f32>(place.x, place.z, -place.y) * INCH;

    var out: Corner;
    out.position = select(vec4<f32>(0.0), position_world_to_clip(on_view), is_there);
    out.place = on_view;
    out.uv = corner.xy + 0.5;
    let alpha = smoothstep(0.0, FADE, share) * (1.0 - smoothstep(1.0 - FADE, 1.0, share));
    out.color = vec4<f32>(mix(look.colors[0], look.colors[1], cloud.shade).rgb, alpha);
    return out;
}

@fragment
fn fragment(in: Corner) -> @location(0) vec4<f32> {
    let color = textureSample(picture, picture_sampler, in.uv) * in.color;
    let on_view = (in.position.xy - view.viewport.xy) / view.viewport.zw;
    let behind = position_ndc_to_world(vec3<f32>(uv_to_ndc(on_view), depth_behind(in.position.xy)));
    let feather = saturate(distance(behind, in.place) / INCH / FEATHER);
    let ahead = -depth_ndc_to_view_z(in.position.z) / INCH;
    let there = haze_until(haze, haze_sampler, on_view, ahead);
    return vec4<f32>(behind_haze(color.rgb, there), color.a * feather);
}
