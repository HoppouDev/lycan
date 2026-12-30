//! Shows the particles of small effects, which `effects.rs` puts in their places.

import bevy_pbr::render::mesh_view_bindings::view;
import bevy_pbr::render::view_transformations::{depth_ndc_to_view_z, position_world_to_clip};
import lycan_render::map::haze::haze::{behind_haze, haze_until};
import lycan_render::map::materials::units::INCH;

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var sparkle: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var picture_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var haze: texture_3d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var haze_sampler: sampler;

/// Is the brightest that anything gets, because the game has bloom for the rest.
const BRIGHTEST: f32 = 8.0;

struct Corner {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
}

@vertex
fn vertex(
    @location(0) middle: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) corner: vec2<f32>,
) -> Corner {
    let on_map = vec3<f32>(middle.x, middle.z, -middle.y);
    let right = view.world_from_view[0].xyz;
    let up = view.world_from_view[1].xyz;
    var out: Corner;
    out.position = position_world_to_clip((on_map + right * corner.x + up * corner.y) * INCH);
    out.uv = uv;
    out.color = color;
    return out;
}

@fragment
fn fragment(in: Corner) -> @location(0) vec4<f32> {
    let color = textureSample(sparkle, picture_sampler, in.uv) * in.color;
    let on_view = (in.position.xy - view.viewport.xy) / view.viewport.zw;
    let ahead = -depth_ndc_to_view_z(in.position.z) / INCH;
    let there = haze_until(haze, haze_sampler, on_view, ahead);
    return vec4<f32>(behind_haze(min(color.rgb, vec3<f32>(BRIGHTEST)), there), color.a);
}
