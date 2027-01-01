//! Draws the wings of insects that fly as the game does.
//!
//! This is `insect_wings.shader` of the game, which shows several copies of each wing that vanish one after another.

import bevy_pbr::render::{
    forward_io::{FragmentOutput, VertexOutput},
    mesh_view_bindings::{globals, view},
    view_transformations::depth_ndc_to_view_z,
};
import lycan_render::map::haze::haze::{behind_haze, haze_until};
import lycan_render::map::materials::light::{lit, rough};
import lycan_render::map::materials::units::INCH;

/// Has the same fields as `Look` in `wings.rs`, and `Wings` in `lycan_map` explains them.
struct Look {
    speed: f32,
    trail: f32,
    strength: f32,
    roughness: f32,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> look: Look;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var repeating: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var colors: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var haze: texture_3d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var haze_sampler: sampler;

/// Returns how much of a copy can be seen, which is the most right after the wing was there.
///
/// The wing goes from the copy 0 to the copy 1 and back.
fn ghost(copy: f32) -> f32 {
    let way = globals.time * look.speed;
    let ahead = fract((way - copy) * 0.5) * 2.0;
    let back = fract((way + copy) * 0.5) * 2.0;
    return 1.0 - saturate(min(ahead, back) / max(look.trail, 1e-4));
}

@fragment
fn fragment(in: VertexOutput) -> FragmentOutput {
    let color = textureSample(colors, repeating, in.uv);
    var copy = 0.0;
    @if(VERTEX_COLORS)
    copy = in.color.r;
    var surface = rough(in.world_position, in.position.xy, normalize(in.world_normal), color.rgb);
    surface.roughness = look.roughness;

    let on_view = (in.position.xy - view.viewport.xy) / view.viewport.zw;
    let ahead = -depth_ndc_to_view_z(in.position.z) / INCH;
    let there = haze_until(haze, haze_sampler, on_view, ahead);
    let covered = saturate(color.a * ghost(copy) * look.strength);
    return FragmentOutput(vec4<f32>(behind_haze(lit(surface), there), covered));
}
