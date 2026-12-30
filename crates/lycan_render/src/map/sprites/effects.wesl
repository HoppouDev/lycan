//! Shows the particles of small effects, which `effects.rs` puts in their places.

import bevy_pbr::render::mesh_view_bindings::{lights, view};
import bevy_pbr::render::view_transformations::{depth_ndc_to_view_z, position_world_to_clip};
import lycan_render::map::haze::haze::{behind_haze, haze_until};
import lycan_render::map::materials::units::INCH;
import lycan_render::map::sprites::light::light_at;

/// Are in the order of `Sprite`.
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var sparkle: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var ripple: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var splash: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var bubble: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var drop: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var paw: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(6) var shoe: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(10) var picture_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(11) var haze: texture_3d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(12) var haze_sampler: sampler;

/// Is the brightest that anything gets, because the game has bloom for the rest.
const BRIGHTEST: f32 = 8.0;
/// Is the most that a particle covers, because a pixel without any alpha left would count as one without a map.
const MOST: f32 = 0.98;
/// Is the bit of a look that says whether the light of the map falls on it, like in `effects.rs`.
const LIT: u32 = 256u;
/// Is the bit for what lies on the ground.
const GROUND: u32 = 512u;
/// Is how many inches nearer that counts, because the mesh of the ground may be a bit higher there.
const NEARER: f32 = 3.0;
/// Is the number of a ball, which has no picture.
const BALL: u32 = 255u;

struct Corner {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) place: vec3<f32>,
    @location(3) @interpolate(flat) look: u32,
}

/// Returns a direction or a place with y up.
fn turned(on_map: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(on_map.x, on_map.z, -on_map.y);
}

@vertex
fn vertex(
    @location(0) middle: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) corner: vec2<f32>,
    @location(4) axis: vec3<f32>,
    @location(5) look: u32,
) -> Corner {
    var out: Corner;
    out.place = turned(middle) * INCH;
    var right = view.world_from_view[0].xyz;
    var up = view.world_from_view[1].xyz;
    if any(axis != vec3<f32>(0.0)) {
        // It flies in this direction, and only turns around it.
        up = normalize(turned(axis));
        right = normalize(cross(up, view.world_position - out.place));
    }
    out.place += (right * corner.x + up * corner.y) * INCH;
    out.position = position_world_to_clip(out.place);
    if (look & GROUND) != 0u {
        let nearer = out.place + normalize(view.world_position - out.place) * NEARER * INCH;
        let there = position_world_to_clip(nearer);
        out.position.z = there.z / there.w * out.position.w;
    }
    out.uv = uv;
    out.color = color;
    out.look = look;
    return out;
}

/// Returns a white ball that is darker where it is turned away from the sun.
fn ball(uv: vec2<f32>) -> vec4<f32> {
    let side = vec2<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0);
    let outside = length(side);
    let ahead = sqrt(max(1.0 - outside * outside, 0.0));
    let normal = (view.world_from_view * vec4<f32>(side, ahead, 0.0)).xyz;
    var shade = 1.0;
    if lights.n_directional_lights > 0u {
        shade = 0.75 + 0.25 * dot(normal, lights.directional_lights[0].direction_to_light);
    }
    return vec4<f32>(vec3<f32>(shade), 1.0 - smoothstep(1.0 - fwidth(outside), 1.0, outside));
}

@fragment
fn fragment(in: Corner) -> @location(0) vec4<f32> {
    let right = dpdx(in.uv);
    let down = dpdy(in.uv);
    var color: vec4<f32>;
    // It needs the size of a pixel, which only is known outside of branches.
    let round = ball(in.uv);
    switch in.look & 0xffu {
        case BALL: { color = round; }
        case 1u: { color = textureSampleGrad(ripple, picture_sampler, in.uv, right, down); }
        case 2u: { color = textureSampleGrad(splash, picture_sampler, in.uv, right, down); }
        case 3u: { color = textureSampleGrad(bubble, picture_sampler, in.uv, right, down); }
        case 4u: { color = textureSampleGrad(drop, picture_sampler, in.uv, right, down); }
        case 5u: { color = textureSampleGrad(paw, picture_sampler, in.uv, right, down); }
        case 6u: { color = textureSampleGrad(shoe, picture_sampler, in.uv, right, down); }
        default: { color = textureSampleGrad(sparkle, picture_sampler, in.uv, right, down); }
    }
    color *= in.color;
    if (in.look & LIT) != 0u {
        color = vec4<f32>(color.rgb * light_at(in.place, in.position.xy), color.a);
    }
    let on_view = (in.position.xy - view.viewport.xy) / view.viewport.zw;
    let ahead = -depth_ndc_to_view_z(in.position.z) / INCH;
    let there = haze_until(haze, haze_sampler, on_view, ahead);
    return vec4<f32>(behind_haze(min(color.rgb, vec3<f32>(BRIGHTEST)), there), min(color.a, MOST));
}
