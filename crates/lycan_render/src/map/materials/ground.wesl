//! Blends the textures that are painted on the ground, like `terrain_surface_layers.slang` of the game.

import bevy_pbr::render::forward_io::{FragmentOutput, VertexOutput};
import lycan_render::map::materials::light::{lit, rough};
import lycan_render::map::materials::prints::printed;

/// Is how many textures there can be.
const LAYERS: u32 = 8u;

/// Has the same fields as `Paint` in `map.rs`, which explains them.
struct Paint {
    layers: array<vec4<f32>, 8>,
    sharpness: f32,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> paint: Paint;
/// Has the numbers of two layers for each place, and how much the second one covers.
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var cover: texture_2d<u32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var repeating: sampler;
/// Have the color and the roughness.
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var color_0: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var color_1: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var color_2: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(6) var color_3: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(7) var color_4: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(8) var color_5: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(9) var color_6: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(10) var color_7: texture_2d<f32>;
/// Have the direction in two numbers, the height, and how much light arrives in dark corners.
@group(constants::MATERIAL_BIND_GROUP) @binding(11) var bumps_0: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(12) var bumps_1: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(13) var bumps_2: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(14) var bumps_3: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(15) var bumps_4: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(16) var bumps_5: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(17) var bumps_6: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(18) var bumps_7: texture_2d<f32>;

/// Is a place on the ground, with how far the next pixels are.
struct Spot {
    uv: vec2<f32>,
    right: vec2<f32>,
    down: vec2<f32>,
}

/// Returns the color and the roughness of a layer.
fn color_of(layer: u32, spot: Spot) -> vec4<f32> {
    let times = paint.layers[layer].x;
    let at = spot.uv * times;
    let x = spot.right * times;
    let y = spot.down * times;
    switch layer {
        case 0u: { return textureSampleGrad(color_0, repeating, at, x, y); }
        case 1u: { return textureSampleGrad(color_1, repeating, at, x, y); }
        case 2u: { return textureSampleGrad(color_2, repeating, at, x, y); }
        case 3u: { return textureSampleGrad(color_3, repeating, at, x, y); }
        case 4u: { return textureSampleGrad(color_4, repeating, at, x, y); }
        case 5u: { return textureSampleGrad(color_5, repeating, at, x, y); }
        case 6u: { return textureSampleGrad(color_6, repeating, at, x, y); }
        default: { return textureSampleGrad(color_7, repeating, at, x, y); }
    }
}

/// Returns the direction, the height and the shade of a layer.
fn bumps_of(layer: u32, spot: Spot) -> vec4<f32> {
    let times = paint.layers[layer].x;
    let at = spot.uv * times;
    let x = spot.right * times;
    let y = spot.down * times;
    switch layer {
        case 0u: { return textureSampleGrad(bumps_0, repeating, at, x, y); }
        case 1u: { return textureSampleGrad(bumps_1, repeating, at, x, y); }
        case 2u: { return textureSampleGrad(bumps_2, repeating, at, x, y); }
        case 3u: { return textureSampleGrad(bumps_3, repeating, at, x, y); }
        case 4u: { return textureSampleGrad(bumps_4, repeating, at, x, y); }
        case 5u: { return textureSampleGrad(bumps_5, repeating, at, x, y); }
        case 6u: { return textureSampleGrad(bumps_6, repeating, at, x, y); }
        default: { return textureSampleGrad(bumps_7, repeating, at, x, y); }
    }
}

/// Returns how much a layer covers another one, where high parts look out (`TerrainHeightBlendWeight`).
fn covering(share: f32, below: f32, above: f32) -> f32 {
    if paint.sharpness < 0.0 {
        return share;
    }
    let most = max(max(below, above), 1e-4);
    let one = below / most + 1.0 - share;
    let other = above / most + share;
    let least = max(one, other) - mix(0.3, 0.02, saturate(paint.sharpness));
    let seen = max(vec2<f32>(one, other) - least, vec2<f32>(0.0));
    return seen.y / (seen.x + seen.y + 1e-6);
}

@fragment
fn fragment(in: VertexOutput) -> FragmentOutput {
    let spot = Spot(in.uv, dpdx(in.uv), dpdy(in.uv));
    let last = vec2<i32>(textureDimensions(cover)) - 1;
    let at = in.uv * vec2<f32>(textureDimensions(cover)) - 0.5;
    let low = vec2<i32>(floor(at));
    let share = fract(at);

    var corners = array<vec3<u32>, 4>();
    var used = 0u;
    for (var i = 0; i < 4; i++) {
        let corner = low + vec2<i32>(i & 1, i >> 1u);
        let packed = textureLoad(cover, clamp(corner, vec2<i32>(0), last), 0).r;
        let below = min(packed & 31u, LAYERS - 1u);
        let above = min((packed >> 5u) & 31u, LAYERS - 1u);
        corners[i] = vec3<u32>(below, above, (packed >> 10u) & 255u);
        used |= (1u << below) | (1u << above);
    }

    // Each texture is only read once, whichever of the four samples around have it.
    var bumps = array<vec4<f32>, 8>();
    for (var layer = 0u; layer < LAYERS; layer++) {
        if (used & (1u << layer)) != 0u {
            bumps[layer] = bumps_of(layer, spot);
        }
    }
    var shares = array<f32, 8>();
    for (var i = 0; i < 4; i++) {
        let near = mix(1.0 - share, share, vec2<f32>(vec2<i32>(i & 1, i >> 1u)));
        let below = corners[i].x;
        let above = corners[i].y;
        let heights = vec2<f32>(bumps[below].z, bumps[above].z)
            * vec2<f32>(paint.layers[below].z, paint.layers[above].z);
        let over = covering(f32(corners[i].z) / 255.0, heights.x, heights.y);
        shares[below] += near.x * near.y * (1.0 - over);
        shares[above] += near.x * near.y * over;
    }

    var color = vec4<f32>(0.0);
    var bump = vec3<f32>(0.0);
    var shade = 0.0;
    for (var layer = 0u; layer < LAYERS; layer++) {
        if shares[layer] > 0.0 {
            color += shares[layer] * color_of(layer, spot);
            let slope = bumps[layer].xy * 2.0 - 1.0;
            let up = sqrt(saturate(1.0 - dot(slope, slope)));
            // The game leaves out y here, which looks like a mistake but is how its ground looks.
            let flatness = paint.layers[layer].y;
            bump += shares[layer] * normalize(vec3<f32>(slope.x * flatness, slope.y, up * flatness));
            shade += shares[layer] * bumps[layer].w;
        }
    }

    // The texture follows the axes of the map, where north is the other way than z in the view.
    let level = normalize(in.world_normal);
    let east = normalize(vec3<f32>(1.0, 0.0, 0.0) - level * level.x);
    let north = cross(level, east);
    let normal = normalize(east * bump.x - north * bump.y + level * bump.z);
    var surface = rough(in.world_position, in.position.xy, normal, color.rgb);
    surface.is_solid = true;
    surface.level = level;
    surface.roughness = color.a;
    surface.shade = shade;
    surface = printed(surface, dpdx(in.world_position.xyz), dpdy(in.world_position.xyz));
    return FragmentOutput(vec4<f32>(lit(surface), 1.0));
}
