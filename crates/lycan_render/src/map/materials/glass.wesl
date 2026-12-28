//! Draws glass as the game does.
//!
//! This is `glass.shader` of the game with its default quality.

import bevy_pbr::render::{
    forward_io::{FragmentOutput, VertexOutput},
    mesh_view_bindings::{view, view_transmission_sampler, view_transmission_texture},
    pbr_lighting::{EnvBRDFApprox, F_AB},
    view_transformations::{
        depth_ndc_to_view_z, ndc_to_uv, position_ndc_to_world, position_world_to_ndc, uv_to_ndc,
    },
};
import lycan_render::map::haze::haze::{behind_haze, haze_until};
import lycan_render::map::materials::behind::depth_behind;
import lycan_render::map::materials::bumps::bent;
import lycan_render::map::materials::light::{REFLECTED, lit, rough, to_camera};
import lycan_render::map::materials::units::INCH;

/// Has the same fields as `Look` in `glass.rs`, and `Glass` in `lycan_map` explains them.
struct Look {
    tint: vec3<f32>,
    roughness: f32,
    absorption: f32,
    blur: f32,
    refraction: f32,
    /// Is 1 with a texture for bumps, and else 0.
    has_bumps: u32,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> look: Look;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var repeating: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var colors: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var bumps: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var haze: texture_3d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var haze_sampler: sampler;

/// Is the size at which the game reads its picture where glass blurs the most, as a power of 2.
const BLURRIEST: f32 = 7.0;
/// Is how many places in the picture are mixed.
const PLACES: u32 = 8u;
/// Is the angle in radians between two of them, which never lets them line up.
const TURN: f32 = 2.3999632;

/// Returns the picture behind the glass, which has no smaller sizes to read as in the game.
fn blurred(uv: vec2<f32>, size: f32) -> vec3<f32> {
    let reach = (exp2(size) - 1.0) / view.viewport.zw;
    var sum = vec3<f32>(0.0);
    for (var i = 0u; i < PLACES; i++) {
        let angle = f32(i) * TURN;
        let away = sqrt((f32(i) + 0.5) / f32(PLACES)) * vec2<f32>(cos(angle), sin(angle));
        let at = saturate(uv + away * reach);
        sum += textureSampleLevel(view_transmission_texture, view_transmission_sampler, at, 0.0).rgb;
    }
    return sum / f32(PLACES);
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    let level = normalize(in.world_normal) * select(-1.0, 1.0, is_front);
    let color = textureSample(colors, repeating, in.uv).rgb * look.tint;
    let bump = textureSample(bumps, repeating, in.uv).rgb * 2.0 - 1.0;
    var normal = level;
    @if(VERTEX_TANGENTS)
    if look.has_bumps == 1u {
        normal = bent(normalize(bump), level, in.world_tangent);
    }
    let to_eye = to_camera(in.world_position);
    let toward_eye = saturate(dot(normal, to_eye));
    let away = EnvBRDFApprox(vec3<f32>(REFLECTED), F_AB(look.roughness, toward_eye));

    // Light goes as far behind the glass as without it, but in another direction.
    let straight = (in.position.xy - view.viewport.xy) / view.viewport.zw;
    let behind = vec3<f32>(uv_to_ndc(straight), depth_behind(in.position.xy));
    let distance = distance(in.world_position.xyz, position_ndc_to_world(behind));
    var uv = straight;
    if view.clip_from_view[3].w != 1.0 {
        let ray = refract(-to_eye, normal, 1.0 / look.refraction);
        uv = ndc_to_uv(position_world_to_ndc(in.world_position.xyz + ray * distance).xy);
    }
    let blur = look.blur * look.roughness * max(1.0 - INCH / max(distance, INCH), 0.0);
    let scene = blurred(uv, sqrt(blur / max(toward_eye, 1e-3)) * BLURRIEST);

    let kept = look.roughness * look.absorption;
    var surface = rough(in.world_position, in.position.xy, normal, color * kept);
    surface.level = level;
    surface.roughness = look.roughness;
    let shining = scene * (1.0 - away) * color * (1.0 - kept);
    let ahead = -depth_ndc_to_view_z(in.position.z) / INCH;
    let there = haze_until(haze, haze_sampler, straight, ahead);
    return FragmentOutput(vec4<f32>(behind_haze(lit(surface) + shining, there), 1.0));
}
