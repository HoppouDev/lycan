//! Draws water as the game does.
//!
//! This is `river.shader` of the game, without parts that none of its materials use.
//! Its names are in the comments, so that both can be compared.

import bevy_pbr::render::{
    forward_io::{FragmentOutput, VertexOutput},
    mesh_view_bindings::{
        depth_prepass_texture, view, view_transmission_sampler, view_transmission_texture,
    },
    pbr_functions::{apply_pbr_lighting, calculate_view, main_pass_post_lighting_processing},
    pbr_lighting::{EnvBRDFApprox, F_AB},
    pbr_types::pbr_input_new,
    view_transformations::{depth_ndc_to_view_z, position_ndc_to_world, uv_to_ndc},
};

/// Has the same fields as `Look` in `water.rs`, and `Flow` in `lycan_map` explains them.
struct Look {
    shallow: vec3<f32>,
    start: f32,
    deep: vec3<f32>,
    depth: f32,
    murk: vec3<f32>,
    murk_depth: f32,
    foam_color: vec3<f32>,
    foam_depth: f32,
    scroll: vec4<f32>,
    waves_tiling: vec2<f32>,
    flow_cycles: vec2<f32>,
    waves_strength: f32,
    flow_tiling: f32,
    flow_strength: f32,
    flow_speed: f32,
    flow_power: f32,
    roughness: f32,
    metallic: f32,
    bend: f32,
    clearness: f32,
    glow: f32,
    sparkle_least: f32,
    sparkle_strength: f32,
    murk_width: f32,
    murk_strength: f32,
    foam_power: f32,
    foam_up: f32,
    foam_tiling: f32,
    foam_flow: f32,
    foam_strength: f32,
    /// Is 1 with a texture for the flow, and else 0.
    has_flow: u32,
    /// Is how long the water has been moving, in seconds.
    time: f32,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> look: Look;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var repeating: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var waves_0: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var waves_1: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var foam_map: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var flow_map: texture_2d<f32>;

/// Is how long an inch is in meters, because the values of the game are in inches.
const INCH: f32 = 0.0254;
/// Is how much nearer than the ground something may be to be seen bent, in inches.
const BENT: f32 = 10.0;
/// Is the brightest light, which the viewer shows as white (`FinalColorClamp`).
///
/// The game allows far more and has bloom, but here it would only make edges of sparkles jagged.
const BRIGHTEST: f32 = 2.5;
/// Is how much a surface that is no metal reflects from straight ahead.
const REFLECTED: f32 = 0.04;
/// Is the average color of the sky of the game.
const SKY: vec3<f32> = vec3<f32>(0.101, 0.319, 0.698);
/// Is less than any depth, so that nothing at all counts as very far away.
const FARTHEST: f32 = 1e-7;

/// Returns a texture that moves with the flow (`SampleFlowLayer`).
///
/// It is read twice, half a cycle apart, and each one fades before it starts over.
/// Two different samples have less contrast together, so `restore` brings it back around `middle`.
fn moving(
    texture: texture_2d<f32>,
    uv: vec2<f32>,
    tiling: f32,
    flow: vec2<f32>,
    cycle: f32,
    middle: f32,
    restore: f32,
) -> vec3<f32> {
    let turns = look.time * look.flow_speed / cycle;
    let first = fract(turns);
    let second = fract(turns + 0.5);
    let share = pow(abs((first - 0.5) * 2.0), look.flow_power);
    let one = textureSample(texture, repeating, (uv - flow * first) * tiling).rgb;
    let other = textureSample(texture, repeating, (uv - flow * second) * tiling).rgb;
    let left = max(0.25, share * share + (1.0 - share) * (1.0 - share));
    let contrast = mix(1.0, inverseSqrt(left), restore);
    return middle + (mix(one, other, share) - middle) * contrast;
}

/// Returns a texture that only moves straight on.
fn scrolling(texture: texture_2d<f32>, uv: vec2<f32>, scroll: vec2<f32>) -> vec3<f32> {
    return textureSample(texture, repeating, uv + look.time * scroll).rgb;
}

/// Returns the depth of what is behind the water at a pixel.
fn depth_behind(pixel: vec2<f32>) -> f32 {
    let last = vec2<i32>(textureDimensions(depth_prepass_texture)) - 1;
    let at = clamp(vec2<i32>(pixel), vec2<i32>(0), last);
    return max(textureLoad(depth_prepass_texture, at, 0), FARTHEST);
}

/// Returns how far away something with this depth is straight ahead, in inches.
fn ahead(depth: f32) -> f32 {
    return -depth_ndc_to_view_z(depth) / INCH;
}

/// Returns the reflection of the sky, which is nearly all the light on the water of the game.
///
/// Bevy has almost none on such a surface, because it takes dark materials for shaded ones.
// shortcut: the sky is one color, read the baked cubemap of the map to reflect trees and clouds.
fn reflect_sky(normal: vec3<f32>, to_camera: vec3<f32>) -> vec3<f32> {
    let color = vec3<f32>(REFLECTED * (1.0 - look.metallic));
    // The surface is seen from below too.
    let facing = abs(dot(normal, to_camera));
    return EnvBRDFApprox(color, F_AB(look.roughness, facing)) * SKY;
}

@fragment
fn fragment(in: VertexOutput) -> FragmentOutput {
    let uv = in.uv;
    var one: vec3<f32>;
    var other: vec3<f32>;
    var foam_share: f32;
    if look.has_flow == 1u {
        let direction = textureSample(flow_map, repeating, uv * look.flow_tiling).rg * 2.0 - 1.0;
        let flow = direction * look.flow_strength;
        let foam_flow = flow * look.foam_flow;
        let cycles = look.flow_cycles;
        one = moving(waves_0, uv, look.waves_tiling.x, flow, cycles.x, 0.5, 1.0);
        other = moving(waves_1, uv, look.waves_tiling.y, flow, cycles.y, 0.5, 1.0);
        foam_share = moving(foam_map, uv, look.foam_tiling, foam_flow, cycles.x, 0.5, 0.0).r;
    } else {
        one = scrolling(waves_0, uv * look.waves_tiling.x, look.scroll.xy);
        other = scrolling(waves_1, uv * look.waves_tiling.y, look.scroll.zw);
        foam_share = scrolling(foam_map, uv * look.foam_tiling, look.scroll.xy).r;
    }

    // The game uses this as the direction in the world, because its water is level (`tangentNormal`).
    var waves = normalize((one * 2.0 - 1.0) + (other * 2.0 - 1.0));
    waves = vec3<f32>(waves.xy * look.waves_strength, waves.z);

    // Sparkles are where both textures with waves differ a lot (`fakeSpecValue`).
    let apart = distance(one.xy, other.xy);
    let steep = distance(one.xy, vec2<f32>(0.5)) * distance(other.xy, vec2<f32>(0.5));
    let sparkle = step(look.sparkle_least, apart * steep * 100.0) * look.sparkle_strength;

    // Depths go straight down, so they don't change with the angle of the camera (`waterColumn`).
    let on_view = (in.position.xy - view.viewport.xy) / view.viewport.zw;
    let behind = depth_behind(in.position.xy);
    let ground = position_ndc_to_world(vec3<f32>(uv_to_ndc(on_view), behind));
    let column = (in.world_position.y - ground.y) / INCH - look.start;

    // What is in front of the ground, like someone who stands in the water, is not bent.
    let bent = saturate(on_view + waves.xy * look.bend);
    let straight = ahead(behind);
    let is_behind = ahead(depth_behind(bent * view.viewport.zw + view.viewport.xy));
    let share = smoothstep(straight - BENT, straight + BENT, is_behind);
    let scene = mix(
        textureSampleLevel(view_transmission_texture, view_transmission_sampler, on_view, 0.0).rgb,
        textureSampleLevel(view_transmission_texture, view_transmission_sampler, bent, 0.0).rgb,
        share,
    );

    // The color of the water filters what is behind it (`scattered` and `transmitted`).
    let color = mix(look.shallow, look.deep, saturate(column / max(0.001, look.depth - look.start)));
    let half_width = max(look.murk_width, 0.0001) * 0.5;
    let murk = smoothstep(look.murk_depth - half_width, look.murk_depth + half_width, column);
    let seen = mix(scene * color, look.murk, murk * look.murk_strength);

    // Foam is where the water is shallow, and only where it looks up.
    var foam = pow(1.0 - saturate(column / max(0.001, look.foam_depth)), look.foam_power);
    foam *= smoothstep(look.foam_up, 1.0, normalize(in.world_normal).y);
    foam = saturate(foam * foam_share * look.foam_strength);
    let lit = mix(color * (1.0 - look.clearness), look.foam_color, foam);

    var surface = pbr_input_new();
    surface.frag_coord = in.position;
    surface.world_position = in.world_position;
    surface.world_normal = normalize(in.world_normal);
    // On a map, y goes to the north and z up.
    surface.N = normalize(vec3<f32>(waves.x, waves.z, -waves.y));
    surface.is_orthographic = view.clip_from_view[3].w == 1.0;
    surface.V = calculate_view(in.world_position, surface.is_orthographic);
    surface.material.base_color = vec4<f32>(lit * (1.0 - look.glow) + sparkle, 1.0);
    surface.material.perceptual_roughness = look.roughness;
    surface.material.metallic = look.metallic;

    var out: FragmentOutput;
    out.color = apply_pbr_lighting(surface);
    // This light was in the picture before, so it is not lit once more (`Emission`).
    let shining = seen * look.clearness * (1.0 - foam) + lit * look.glow
        + reflect_sky(surface.N, surface.V);
    out.color = vec4<f32>(min(out.color.rgb + shining, vec3<f32>(BRIGHTEST)), 1.0);
    out.color = main_pass_post_lighting_processing(surface, out.color);
    return out;
}
