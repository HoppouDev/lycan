//! Draws the faces of characters as the game does.
//!
//! This is `toon_face.shader` of the game.

import bevy_pbr::render::{
    forward_io::{FragmentOutput, VertexOutput},
    mesh_functions::get_tag,
    mesh_view_bindings::view,
    view_transformations::depth_ndc_to_view_z,
};
import lycan_render::map::haze::haze::{behind_haze, haze_until};
import lycan_render::map::materials::light::{light_on, masked, rough};
import lycan_render::map::materials::units::INCH;

/// Has the same fields as `Look` in `face.rs`, which explains them.
struct Look {
    tiles: array<vec4<f32>, 6>,
    iris_color: vec3<f32>,
    extra_weight: f32,
    eyebrow_color: vec3<f32>,
    threshold: f32,
    extra_color: vec3<f32>,
    smoothness: f32,
    shine: vec3<f32>,
    roughness: f32,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> look: Look;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var repeating: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var eyes: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var eye_mask: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var irises: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var extra: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(6) var mouth: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(7) var eyebrows: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(8) var shine: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(9) var haze: texture_3d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(10) var haze_sampler: sampler;

/// Lets whatever a picture covers at all count as covered completely.
const COMPLETELY: f32 = 999999.0;

/// Returns the color of a picture at a place on the face.
fn read(number: u32, sheet: texture_2d<f32>, uv: vec2<f32>) -> vec4<f32> {
    let tile = look.tiles[number];
    return textureSample(sheet, repeating, tile.xy + fract(uv) * tile.zw);
}

/// Returns the color of the irises, each of which stays in its half of the face wherever it looks.
fn read_iris(uv: vec2<f32>, gaze: vec2<f32>) -> vec4<f32> {
    let tile = look.tiles[2];
    let side = step(0.5, fract(uv.x)) * 0.5;
    let inside = saturate(vec2<f32>((fract(uv.x) - side) * 2.0, fract(uv.y)) + gaze);
    let moved = vec2<f32>(inside.x * 0.5 + side, inside.y);
    return textureSample(irises, repeating, tile.xy + moved * tile.zw);
}

@fragment
fn fragment(in: VertexOutput) -> FragmentOutput {
    let eye = read(0u, eyes, in.uv);
    let mask = read(1u, eye_mask, in.uv);
    var iris = read_iris(in.uv, unpack2x16snorm(get_tag(in.instance_index)));
    let more = read(3u, extra, in.uv);
    let lips = read(4u, mouth, in.uv);
    let brow = read(5u, eyebrows, in.uv);
    iris.a *= f32(mask.r > 0.001);
    var color = mix(eye.rgb, iris.rgb * look.iris_color, iris.a);
    color = mix(color, look.extra_color, saturate(more.a * look.extra_weight * (1.0 - eye.a * 2.0)));
    color = mix(color, lips.rgb, saturate(lips.a * COMPLETELY));
    color = mix(color, brow.rgb * look.eyebrow_color, saturate(brow.a * COMPLETELY));
    let covered = saturate(eye.a + iris.a + more.a + lips.a + brow.a);

    // The shader of the game forgets the normal, so the sun falls on all faces as if they looked up.
    var surface = rough(in.world_position, in.position.xy, vec3<f32>(0.0, 1.0, 0.0), color);
    surface.level = normalize(in.world_normal);
    surface.roughness = look.roughness;
    let light = light_on(surface);
    let share = smoothstep(
        look.threshold - look.smoothness,
        look.threshold + look.smoothness,
        light.sun.r + light.around.r,
    );
    let mirrored = masked(
        light.shine, textureSample(shine, repeating, in.uv * look.shine.x).r, look.shine.y, look.shine.z,
    );
    let shown = mix(light.around, vec3<f32>(1.0), share) * color + mirrored;

    let on_view = (in.position.xy - view.viewport.xy) / view.viewport.zw;
    let ahead = -depth_ndc_to_view_z(in.position.z) / INCH;
    let there = haze_until(haze, haze_sampler, on_view, ahead);
    return FragmentOutput(vec4<f32>(behind_haze(shown, there), covered));
}
