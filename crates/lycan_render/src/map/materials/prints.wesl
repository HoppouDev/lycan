//! Presses footprints into the ground, like `decals.slangh` of the game.
//!
//! They change the surface before any light falls on it, and seem deep because the view into them is followed.

import lycan_render::map::materials::bumps::bent;
import lycan_render::map::materials::light::{Surface, to_camera};
import lycan_render::map::materials::units::INCH;

/// Has the same fields as `Feet` in `ground.rs`, which explains them.
struct Feet {
    shapes: array<vec4<f32>, 2>,
    shades: array<vec4<f32>, 2>,
}

/// Is what `prints.rs` packs.
@group(constants::MATERIAL_BIND_GROUP) @binding(19) var<storage, read> prints: array<vec4<u32>>;
@group(constants::MATERIAL_BIND_GROUP) @binding(29) var repeating: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(20) var paw_colors: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(21) var paw_bumps: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(22) var paw_heights: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(23) var paw_shades: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(24) var shoe_colors: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(25) var shoe_bumps: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(26) var shoe_heights: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(27) var shoe_shades: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(28) var<uniform> feet: Feet;

/// Are the same as in `prints.rs`.
const CELLS: u32 = 64u;
const FIRST_CELL: u32 = 385u;
/// Is how thick a print is in inches, with one half above the ground and the other below it.
const THICK: f32 = 8.0;
/// Is how many steps the view into a hollow takes.
const STEPS: f32 = 32.0;
/// Is over which part of the height a hollow vanishes that fills up.
const SOFTNESS: f32 = 0.07;
/// Is how much the ground may be turned away from a print, as the cosine.
const TURNED: f32 = 0.55;

/// Is a place in the textures of a print, with how far the next pixels are.
struct Spot {
    is_shoe: bool,
    uv: vec2<f32>,
    right: vec2<f32>,
    down: vec2<f32>,
}

/// Returns how high the ground is there, from 0 to 1.
///
/// Its edge is flat, so it makes no difference that the texture repeats.
fn height_at(spot: Spot, uv: vec2<f32>) -> f32 {
    if spot.is_shoe {
        return textureSampleGrad(shoe_heights, repeating, uv, spot.right, spot.down).r;
    }
    return textureSampleGrad(paw_heights, repeating, uv, spot.right, spot.down).r;
}

/// Returns the place that a view into the hollow hits (`ParallaxOcclusion_Grad`).
fn hit(spot: Spot, along: vec2<f32>) -> vec2<f32> {
    let each = along / STEPS;
    var uv = spot.uv;
    var level = 0.0;
    var depth = 1.0 - height_at(spot, uv);
    for (var i = 0; i < i32(STEPS) && depth > level; i++) {
        level += 1.0 / STEPS;
        uv -= each;
        depth = 1.0 - height_at(spot, uv);
    }
    // The hit is somewhere between the last two steps.
    let last = uv + each;
    let after = depth - level;
    let before = 1.0 - height_at(spot, last) - level + 1.0 / STEPS;
    return saturate(mix(uv, last, after / (after - before)));
}

/// Returns the surface with a single print in it, which has this number.
fn with_print(surface: Surface, number: u32, x: vec3<f32>, y: vec3<f32>) -> Surface {
    let place = bitcast<vec4<f32>>(prints[1u + number * 3u]);
    let side = bitcast<vec4<f32>>(prints[2u + number * 3u]);
    let ahead = bitcast<vec4<f32>>(prints[3u + number * 3u]).xyz;
    let kind = u32(side.w);
    let shape = feet.shapes[kind];
    if shape.x == 0.0 {
        return surface;
    }
    let up = cross(side.xyz, ahead);
    // Textures go down where feet go back.
    let axes = mat3x3<f32>(side.xyz / shape.x, -ahead / shape.y, up / THICK);
    let inside = (surface.place.xyz / INCH - place.xyz) * axes;
    if !all(abs(inside) < vec3<f32>(0.5)) {
        return surface;
    }
    var spot = Spot(kind == 1u, inside.xy + 0.5, (x / INCH * axes).xy, (y / INCH * axes).xy);
    let to_eye = to_camera(surface.place);
    spot.uv = hit(spot, shape.z * vec2<f32>(dot(to_eye, side.xyz), -dot(to_eye, ahead)));

    var own: vec4<f32>;
    var bump: vec3<f32>;
    var shade = feet.shades[kind].xyz;
    if spot.is_shoe {
        own = textureSampleGrad(shoe_colors, repeating, spot.uv, spot.right, spot.down);
        bump = textureSampleGrad(shoe_bumps, repeating, spot.uv, spot.right, spot.down).xyz;
        shade *= textureSampleGrad(shoe_shades, repeating, spot.uv, spot.right, spot.down).xyz;
    } else {
        own = textureSampleGrad(paw_colors, repeating, spot.uv, spot.right, spot.down);
        bump = textureSampleGrad(paw_bumps, repeating, spot.uv, spot.right, spot.down).xyz;
        shade *= textureSampleGrad(paw_shades, repeating, spot.uv, spot.right, spot.down).xyz;
    }

    // It fills up from the bottom, and gets weaker meanwhile.
    let left = place.w;
    let level = 1.0 - left;
    let softness = min(SOFTNESS, min(level, left));
    let is_seen = smoothstep(level - softness, level + 0.001, height_at(spot, spot.uv));
    let facing = smoothstep(TURNED, 1.0, dot(surface.normal, up));
    let share = own.a * left * facing * select(1.0, is_seen, level > 0.0);

    var pressed = surface;
    pressed.color = mix(surface.color, own.rgb * facing, shape.w * share);
    let bumpy = bent(normalize(bump * 2.0 - 1.0), up, vec4<f32>(side.xyz, -1.0));
    pressed.normal = normalize(mix(surface.normal, bumpy, share));
    pressed.roughness = mix(surface.roughness, shade.x, share);
    pressed.metalness = mix(surface.metalness, shade.y, share);
    pressed.shade = mix(surface.shade, shade.z, share);
    return pressed;
}

/// Returns the surface with all prints in it, where `x` and `y` are how far the next pixels are.
fn printed(surface: Surface, x: vec3<f32>, y: vec3<f32>) -> Surface {
    // This is the corner of the cells, and how many there are for each inch.
    let grid = bitcast<vec4<f32>>(prints[0]);
    let at = floor((surface.place.xz / INCH - grid.xy) * grid.z);
    if grid.z == 0.0 || any(at < vec2<f32>(0.0)) || any(at >= vec2<f32>(f32(CELLS))) {
        return surface;
    }
    let cell = prints[FIRST_CELL + u32(at.x) + u32(at.y) * CELLS];
    var pressed = surface;
    for (var part = 0u; part < 4u; part++) {
        var bits = cell[part];
        while bits != 0u {
            pressed = with_print(pressed, part * 32u + firstTrailingBit(bits), x, y);
            bits &= bits - 1u;
        }
    }
    return pressed;
}
