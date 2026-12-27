//! Blends the textures that are painted on the ground, and lights them like everything else.

import bevy_pbr::render::{
    forward_io::{FragmentOutput, VertexOutput},
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
};

/// Is how often each texture repeats from one side of the ground to the other.
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> repeats: array<vec4<f32>, 2>;
/// Has the numbers of two textures for each place, and how much the second one covers.
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var cover: texture_2d<u32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var repeating: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(103) var layer_0: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(104) var layer_1: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(105) var layer_2: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(106) var layer_3: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(107) var layer_4: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(108) var layer_5: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(109) var layer_6: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(110) var layer_7: texture_2d<f32>;

/// Is how many textures there can be.
const LAYERS: u32 = 8u;

/// Returns the color of a texture on the ground.
fn look_up(layer: u32, uv: vec2<f32>, right: vec2<f32>, down: vec2<f32>) -> vec3<f32> {
    let times = repeats[layer / 4u][layer % 4u];
    let at = uv * times;
    let x = right * times;
    let y = down * times;
    switch layer {
        case 0u: { return textureSampleGrad(layer_0, repeating, at, x, y).rgb; }
        case 1u: { return textureSampleGrad(layer_1, repeating, at, x, y).rgb; }
        case 2u: { return textureSampleGrad(layer_2, repeating, at, x, y).rgb; }
        case 3u: { return textureSampleGrad(layer_3, repeating, at, x, y).rgb; }
        case 4u: { return textureSampleGrad(layer_4, repeating, at, x, y).rgb; }
        case 5u: { return textureSampleGrad(layer_5, repeating, at, x, y).rgb; }
        case 6u: { return textureSampleGrad(layer_6, repeating, at, x, y).rgb; }
        default: { return textureSampleGrad(layer_7, repeating, at, x, y).rgb; }
    }
}

/// Returns the color of the ground at a place, which goes from 0 to 1 over all of it.
fn painted(uv: vec2<f32>) -> vec3<f32> {
    let right = dpdx(uv);
    let down = dpdy(uv);
    let last = vec2<i32>(textureDimensions(cover)) - 1;
    let at = uv * vec2<f32>(textureDimensions(cover)) - 0.5;
    let low = vec2<i32>(floor(at));
    let share = fract(at);
    // Each texture is only read once, whichever of the four samples around have it.
    var shares = array<f32, 8>();
    for (var i = 0; i < 4; i++) {
        let corner = vec2<i32>(i & 1, i >> 1u);
        let packed = textureLoad(cover, clamp(low + corner, vec2<i32>(0), last), 0).r;
        let near = mix(1.0 - share, share, vec2<f32>(corner));
        let over = f32((packed >> 10u) & 255u) / 255.0;
        shares[min(packed & 31u, LAYERS - 1u)] += near.x * near.y * (1.0 - over);
        shares[min((packed >> 5u) & 31u, LAYERS - 1u)] += near.x * near.y * over;
    }
    var color = vec3<f32>(0.0);
    for (var layer = 0u; layer < LAYERS; layer++) {
        if shares[layer] > 0.0 {
            color += shares[layer] * look_up(layer, uv, right, down);
        }
    }
    return color;
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var surface = pbr_input_from_standard_material(in, is_front);
    surface.material.base_color = vec4<f32>(painted(in.uv), 1.0);
    var out: FragmentOutput;
    out.color = apply_pbr_lighting(surface);
    out.color = main_pass_post_lighting_processing(surface, out.color);
    return out;
}
