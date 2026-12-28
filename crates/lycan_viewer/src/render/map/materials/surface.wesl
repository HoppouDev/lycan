//! Draws everything on the map but its ground and its water, with ports of the shaders of the game.
//!
//! Each kind of material sets one of `PLANT`, `VARIED`, `FUZZ`, `FUR` and `BANK`, or none.

@if(BINDLESS)
import bevy_render::bindless::{bindless_samplers_filtering, bindless_textures_2d};
import bevy_pbr::render::{
    mesh_bindings::mesh,
    mesh_functions::{
        get_world_from_local, mesh_normal_local_to_world, mesh_position_local_to_world,
    },
    view_transformations::position_world_to_clip,
};
@if(PREPASS_PIPELINE)
import bevy_pbr::prepass::io::{decompress_vertex, Vertex, VertexOutput};
@if(PREPASS_PIPELINE && PREPASS_FRAGMENT)
import bevy_pbr::prepass::io::FragmentOutput;
@if(!PREPASS_PIPELINE)
import bevy_pbr::render::forward_io::{decompress_vertex, FragmentOutput, Vertex, VertexOutput};
@if(PREPASS_PIPELINE)
import bevy_render::globals::Globals;
@if(!PREPASS_PIPELINE)
import bevy_pbr::render::mesh_view_bindings::globals;
@if(!PREPASS_PIPELINE)
import lycan_viewer::render::map::materials::light::{lit, rough, to_camera};

/// Has the same fields as `Look` in `surface.rs`, which explains them.
struct Look {
    color: vec4<f32>,
    least: f32,
    shine: f32,
    roughness: f32,
    metalness: f32,
    roughness_power: f32,
    sun_shade: f32,
    brightest: f32,
    second: vec3<f32>,
    second_power: f32,
    wind_color: vec3<f32>,
    texture_weight: f32,
    wind: vec4<f32>,
    flutter: vec4<f32>,
    mask: vec4<f32>,
    direction: vec2<f32>,
    offset: vec2<f32>,
    strands: vec4<f32>,
    ends: vec2<f32>,
    sharpness: f32,
    layers: array<vec4<f32>, 4>,
    layers_roughness: vec4<f32>,
}

/// Has the numbers of everything that belongs to a material, in the order of their bindings.
struct Numbers {
    look: u32,
    repeating: u32,
    colors: u32,
    bumps: u32,
    shade: u32,
    noise: u32,
    extra: u32,
    colors_1: u32,
    colors_2: u32,
    colors_3: u32,
    bumps_1: u32,
    bumps_2: u32,
    bumps_3: u32,
}

/// Bevy binds the materials of all copies together if the graphics card can do that.
@if(BINDLESS) {
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<storage> numbers: array<Numbers>;
@group(constants::MATERIAL_BIND_GROUP) @binding(10) var<storage> looks: array<Look>;
/// Are the values of the material that `choose` has found.
var<private> look: Look;
var<private> own: Numbers;
}
@else {
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> look: Look;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var repeating: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var colors: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var bumps: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var shade: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var noise: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(6) var extra: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(7) var colors_1: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(8) var colors_2: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(9) var colors_3: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(10) var bumps_1: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(11) var bumps_2: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(12) var bumps_3: texture_2d<f32>;
const own: Numbers = Numbers(0u, 1u, 2u, 3u, 4u, 5u, 6u, 7u, 8u, 9u, 10u, 11u, 12u);
}

/// Finds the material of a copy, which has to happen before anything else.
fn choose(instance: u32) {
    @if(BINDLESS) {
        own = numbers[mesh[instance].material_and_lightmap_bind_group_slot & 0xffffu];
        look = looks[own.look];
    }
}

/// Returns the color of a texture with this number.
fn read(number: u32, uv: vec2<f32>) -> vec4<f32> {
    @if(BINDLESS)
    return textureSample(bindless_textures_2d[number], bindless_samplers_filtering[own.repeating], uv);
    @else {
        switch number {
            case 3u: { return textureSample(bumps, repeating, uv); }
            case 4u: { return textureSample(shade, repeating, uv); }
            case 5u: { return textureSample(noise, repeating, uv); }
            case 6u: { return textureSample(extra, repeating, uv); }
            case 7u: { return textureSample(colors_1, repeating, uv); }
            case 8u: { return textureSample(colors_2, repeating, uv); }
            case 9u: { return textureSample(colors_3, repeating, uv); }
            case 10u: { return textureSample(bumps_1, repeating, uv); }
            case 11u: { return textureSample(bumps_2, repeating, uv); }
            case 12u: { return textureSample(bumps_3, repeating, uv); }
            default: { return textureSample(colors, repeating, uv); }
        }
    }
}

/// Returns the finest color of `noise` or `extra`.
fn read_finest(number: u32, uv: vec2<f32>) -> vec4<f32> {
    @if(BINDLESS)
    return textureSampleLevel(bindless_textures_2d[number], bindless_samplers_filtering[own.repeating], uv, 0.0);
    @else {
        if number == own.noise {
            return textureSampleLevel(noise, repeating, uv, 0.0);
        }
        return textureSampleLevel(extra, repeating, uv, 0.0);
    }
}

/// Returns how many pixels `colors` or `extra` has.
fn size_of(number: u32) -> vec2<f32> {
    @if(BINDLESS)
    return vec2<f32>(textureDimensions(bindless_textures_2d[number]));
    @else {
        if number == own.colors {
            return vec2<f32>(textureDimensions(colors));
        }
        return vec2<f32>(textureDimensions(extra));
    }
}

/// Has the time in seconds, for which the depth pass has another place.
@if(PREPASS_PIPELINE)
@group(0) @binding(1) var<uniform> globals: Globals;

/// Is how many meters an inch has.
const INCH: f32 = 0.0254;

/// Returns a place in the inches of the map, where y goes to the north.
fn on_map(place: vec3<f32>) -> vec2<f32> {
    return vec2<f32>(place.x, -place.z) / INCH;
}

/// Returns how strong the wind is at a place from 0 to 1.
fn gust(place: vec2<f32>, delay: f32) -> f32 {
    let speed = look.wind.x;
    let size = look.wind.y;
    let at = place / size + look.direction * globals.time * speed / size + delay * look.wind.w;
    return read_finest(own.noise, at).r;
}

/// Returns how far the wind moves a plant in inches (`MainVs` of `foliage_grass.shader`).
fn swayed(place: vec2<f32>, uv: vec2<f32>, delay: f32) -> vec2<f32> {
    let on_mask = (place - look.mask.xy) / look.mask.z + 0.5;
    let turn = (read_finest(own.extra, on_mask).xy - 0.5) * look.mask.w;
    let weight = saturate(abs(turn.x) + abs(turn.y));
    let wind = gust(place, delay);
    let at = (place + look.direction * globals.time * look.flutter.x) / look.flutter.y;
    let small = read_finest(own.noise, at).r;
    let strength = wind + small * look.flutter.z * mix(wind * wind, 1.0, weight);
    return -(look.direction + turn) * look.wind.z * strength * (1.0 - uv.y);
}

@vertex
fn vertex(packed: Vertex) -> VertexOutput {
    choose(packed.instance_index);
    let corner = decompress_vertex(packed, packed.instance_index);
    let world = get_world_from_local(packed.instance_index);
    var out: VertexOutput;
    out.world_position = mesh_position_local_to_world(world, vec4<f32>(corner.position, 1.0));
    @if(SWAYS) {
        var delay = 0.0;
        @if(VERTEX_COLORS)
        delay = corner.color.r;
        let moved = swayed(on_map(out.world_position.xyz), corner.uv, delay) * INCH;
        out.world_position.x += moved.x;
        out.world_position.z -= moved.y;
    }
    out.position = position_world_to_clip(out.world_position.xyz);
    @if(UNCLIPPED_DEPTH_ORTHO_EMULATION)
    out.unclipped_depth = out.position.z;
    @if(VERTEX_UVS_A)
    out.uv = corner.uv;
    @if(VERTEX_NORMALS && (!PREPASS_PIPELINE || NORMAL_PREPASS_OR_DEFERRED_PREPASS))
    out.world_normal = mesh_normal_local_to_world(corner.normal, packed.instance_index);
    @if(VERTEX_COLORS)
    out.color = corner.color;
    @if(PLANT && VERTEX_COLORS && !PREPASS_PIPELINE)
    out.color.r = gust(on_map(out.world_position.xyz), corner.color.r);
    out.instance_index = packed.instance_index;
    return out;
}

/// Returns numbers between 0 and 1 that look random.
fn random(at: vec2<f32>, by: vec3<f32>) -> f32 {
    var p = fract(at.xyx * by);
    p += dot(p, p.yzx + 33.33);
    return fract((p.x + p.y) * p.z);
}

/// Returns how far outside a place is on strands and hair from 0 to 1, which corners have as red.
fn outside(in: VertexOutput) -> f32 {
    @if(VERTEX_COLORS)
    return in.color.r;
    @else
    return 0.0;
}

/// Leaves out a pixel of the depth, which the pass for the color leaves out as well.
///
/// That pass only draws where the depth is the same, so it can skip hidden pixels before this.
fn leave_out() {
    @if(PREPASS_PIPELINE)
    discard;
}

/// Returns the color of a place, and leaves out those that are not covered.
fn painted(in: VertexOutput) -> vec4<f32> {
    var uv = in.uv;
    @if(FUZZ)
    uv *= look.strands.x;
    @if(PLANT) {
        // These textures don't repeat in the game.
        let edge = 0.5 / size_of(own.colors);
        uv = clamp(uv, edge, 1.0 - edge);
    }
    var color = read(own.colors, uv);
    let far = outside(in);
    @if(FUZZ) {
        let strand = in.uv * look.strands.y;
        let length = random(floor(strand), vec3<f32>(0.1031));
        let height = length * read(own.extra, uv).r;
        let is_beside = distance(fract(strand) * 2.0, vec2<f32>(1.0)) + far * look.strands.w > look.strands.z;
        if is_beside || height < look.ends.x + far * look.ends.y {
            leave_out();
        }
        color = vec4<f32>(color.rgb * sqrt(far + 0.3), 1.0);
    }
    @if(FUR) {
        let hair = read(own.noise, in.uv * look.strands.x).r;
        let share = select(far, pow(far, 2.2), look.strands.w > 0.5);
        if mix(hair, 1.0, look.strands.z) < share {
            leave_out();
        }
        color = vec4<f32>(color.rgb * mix(1.0, hair, look.strands.y), 1.0);
    }
    if color.a < look.least {
        leave_out();
    }
    return color;
}

/// Leaves holes in the depth and in shadows as well.
@if(PREPASS_PIPELINE && PREPASS_FRAGMENT)
@fragment
fn fragment(in: VertexOutput) -> FragmentOutput {
    choose(in.instance_index);
    painted(in);
    var out: FragmentOutput;
    @if(UNCLIPPED_DEPTH_ORTHO_EMULATION)
    out.frag_depth = in.unclipped_depth;
    return out;
}

@if(PREPASS_PIPELINE && !PREPASS_FRAGMENT)
@fragment
fn fragment(in: VertexOutput) {
    choose(in.instance_index);
    painted(in);
}

/// Returns a direction that was folded into two numbers.
fn unfolded(folded: vec2<f32>) -> vec3<f32> {
    let side = vec2<f32>(folded.x + folded.y - 1.00392163, folded.x - folded.y);
    return normalize(vec3<f32>(side, 1.0 - abs(side.x) - abs(side.y)));
}

/// Returns a direction on the surface in the world.
///
/// The meshes don't have the directions of their textures, but neighboring pixels tell them.
fn bent(bump: vec3<f32>, normal: vec3<f32>, place: vec3<f32>, uv: vec2<f32>) -> vec3<f32> {
    let right = cross(dpdy(place), normal);
    let down = cross(normal, dpdx(place));
    let turn = sign(dot(dpdx(place), right));
    let u = (right * dpdx(uv.x) + down * dpdy(uv.x)) * turn;
    let v = (right * dpdx(uv.y) + down * dpdy(uv.y)) * turn;
    if min(dot(u, u), dot(v, v)) <= 0.0 {
        return normal;
    }
    return normalize(bump.x * normalize(u) + bump.y * normalize(v) + bump.z * normal);
}

/// Returns the color of a plant, which gets another one below and in the wind.
@if(PLANT)
fn dyed(color: vec3<f32>, in: VertexOutput) -> vec3<f32> {
    // Corners have the wind instead of their color, as in the game.
    @if(VERTEX_COLORS)
    let wind = in.color.r;
    @else
    let wind = gust(on_map(in.world_position.xyz), 0.0);
    let own = mix(look.color.rgb, look.wind_color, wind);
    let low = saturate(pow(max(in.uv.y, 0.0), look.second_power));
    return own * mix(vec3<f32>(1.0), look.second, low) * mix(vec3<f32>(1.0), color, look.texture_weight);
}

/// Returns the color that a flower has where it stands.
@if(VARIED)
fn picked(instance: u32) -> vec3<f32> {
    let place = on_map(get_world_from_local(instance)[3].xyz);
    let at = (place + look.offset) * look.wind.x / 1000.0;
    let chance = random(place, vec3<f32>(0.1031, 0.1030, 0.0973)) * 2.0 - 1.0;
    let share = fract(read_finest(own.noise, at).r + chance * look.wind.y);
    let edge = 0.5 / size_of(own.extra).x;
    return read_finest(own.extra, vec2<f32>(clamp(share, edge, 1.0 - edge), 0.5)).rgb;
}

/// Is the mixed bank of a river.
@if(BANK)
struct Mixed {
    color: vec3<f32>,
    roughness: f32,
    bump: vec3<f32>,
}

/// Mixes the four textures of the bank by the colors of corners.
@if(BANK)
fn mixed(in: VertexOutput) -> Mixed {
    var corner = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    @if(VERTEX_COLORS)
    corner = saturate(in.color);
    let last = pow(corner.a, look.sharpness);
    let others = pow(corner.rgb, vec3<f32>(look.sharpness));
    let shares = vec4<f32>(others / max(others.x + others.y + others.z, 1e-4) * (1.0 - last), last);
    let layers = look.layers;
    let color = read(own.colors, in.uv * layers[0].w).rgb * layers[0].rgb * shares.x
        + read(own.colors_1, in.uv * layers[1].w).rgb * layers[1].rgb * shares.y
        + read(own.colors_2, in.uv * layers[2].w).rgb * layers[2].rgb * shares.z
        + read(own.colors_3, in.uv * layers[3].w).rgb * layers[3].rgb * shares.w;
    let bump = read(own.bumps, in.uv * layers[0].w).rgb * shares.x
        + read(own.bumps_1, in.uv * layers[1].w).rgb * shares.y
        + read(own.bumps_2, in.uv * layers[2].w).rgb * shares.z
        + read(own.bumps_3, in.uv * layers[3].w).rgb * shares.w;
    return Mixed(color, dot(look.layers_roughness, shares), bump * 2.0 - 1.0);
}

@if(!PREPASS_PIPELINE)
@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    choose(in.instance_index);
    let paint = painted(in);
    let normal = normalize(in.world_normal) * select(-1.0, 1.0, is_front);
    var surface = rough(in.world_position, in.position.xy, normal, paint.rgb * look.color.rgb);
    surface.roughness = look.roughness;
    surface.metalness = look.metalness;
    surface.shine = look.shine;
    surface.brightest = look.brightest;
    @if(FUZZ) {
        // The game does not light moss at all.
        return FragmentOutput(vec4<f32>(surface.color, 1.0));
    }
    @if(PLANT)
    surface.color = dyed(paint.rgb, in);
    @if(VARIED)
    surface.color *= picked(in.instance_index);
    @if(FUR) {
        let edge = pow(1.0 - saturate(dot(normal, to_camera(in.world_position))), look.second_power);
        surface.color += look.second * saturate(edge / look.ends.x);
    }
    @if(BANK) {
        let bank = mixed(in);
        surface.color = bank.color;
        surface.roughness = bank.roughness;
        surface.normal = bent(bank.bump, normal, in.world_position.xyz, in.uv);
    }
    @if(BUMPS) {
        let bump = read(own.bumps, in.uv).rgb;
        surface.roughness = pow(bump.b, look.roughness_power);
        surface.normal = bent(unfolded(bump.rg), normal, in.world_position.xyz, in.uv);
    }
    @if(!BANK && !PLANT && !FUR) {
        surface.shade = read(own.shade, in.uv).r;
        surface.sun_shade = mix(1.0, surface.shade, look.sun_shade);
    }
    return FragmentOutput(vec4<f32>(lit(surface), look.color.a));
}
