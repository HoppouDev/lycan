//! Draws everything on the map but its ground and its water, with ports of the shaders of the game.
//!
//! Each kind of material sets one of `PLANT`, `VARIED`, `FUZZ`, `FUR`, `BANK`, `SKIN`, `FISH`, `LINE` and `UNLIT`, or none.

@if(BINDLESS)
import bevy_render::bindless::{
    bindless_samplers_filtering, bindless_textures_2d, bindless_textures_3d,
};
import bevy_pbr::render::{
    mesh_bindings::mesh,
    mesh_functions::{
        get_tag, get_world_from_local, mesh_normal_local_to_world, mesh_position_local_to_world,
        mesh_tangent_local_to_world,
    },
    view_transformations::{depth_ndc_to_view_z, position_world_to_clip},
};
@if(MORPH_TARGETS)
import bevy_pbr::render::morph::{layer_count, morph_normal, morph_position, weight_at};
@if(SKINNED)
import bevy_pbr::render::skinning::{skin_model, skin_normals};
@if(PREPASS_PIPELINE)
import bevy_pbr::prepass::io::{decompress_vertex, Vertex, VertexOutput};
@if(PREPASS_PIPELINE && PREPASS_FRAGMENT)
import bevy_pbr::prepass::io::FragmentOutput;
@if(!PREPASS_PIPELINE)
import bevy_pbr::render::forward_io::{decompress_vertex, FragmentOutput, Vertex, VertexOutput};
@if(PREPASS_PIPELINE)
import bevy_render::globals::Globals;
@if(SHADOW)
import bevy_pbr::render::mesh_view_bindings::view;
@if(!PREPASS_PIPELINE)
import bevy_pbr::render::mesh_view_bindings::{globals, lights, view};
@if(!PREPASS_PIPELINE)
import lycan_render::map::haze::haze::{at_haze, behind_haze, haze_until};
@if(!PREPASS_PIPELINE)
import lycan_render::map::materials::bumps::bent;
@if(!PREPASS_PIPELINE)
import lycan_render::map::materials::light::{Light, light_on, masked, rough, shown, to_camera};
import lycan_render::map::materials::units::INCH;

/// Has the same fields as `Look` in `surface.rs`, which explains them.
struct Look {
    color: vec4<f32>,
    least: f32,
    roughness: f32,
    metalness: f32,
    roughness_power: f32,
    sun_shade: f32,
    shine_shade: f32,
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
    shine: vec3<f32>,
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
    haze: u32,
    haze_sampler: u32,
    contact: u32,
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
@group(constants::MATERIAL_BIND_GROUP) @binding(13) var haze: texture_3d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(14) var haze_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(15) var contact: texture_2d<f32>;
const own: Numbers = Numbers(0u, 1u, 2u, 3u, 4u, 5u, 6u, 7u, 8u, 9u, 10u, 11u, 12u, 13u, 14u, 15u);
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

/// Returns the time in seconds with which the wind blows.
///
/// It stands still for all but the sharpest shadows, because those are kept while only plants move.
fn now() -> f32 {
    @if(SHADOW) {
        // Only this part has the mark of `mark_sharpest` in `light.rs`.
        if view.clip_from_view[0][1] == 0.0 {
            return 0.0;
        }
    }
    return globals.time;
}

/// Returns a place in the inches of the map, where y goes to the north.
fn on_map(place: vec3<f32>) -> vec2<f32> {
    return vec2<f32>(place.x, -place.z) / INCH;
}

/// Returns how strong the wind is at a place from 0 to 1.
fn gust(place: vec2<f32>, delay: f32) -> f32 {
    let speed = look.wind.x;
    let size = look.wind.y;
    let at = place / size + look.direction * now() * speed / size + delay * look.wind.w;
    return read_finest(own.noise, at).r;
}

/// Returns how far the wind moves a plant in inches (`MainVs` of `foliage_grass.shader`).
fn swayed(place: vec2<f32>, uv: vec2<f32>, delay: f32) -> vec2<f32> {
    let on_mask = (place - look.mask.xy) / look.mask.z + 0.5;
    let turn = (read_finest(own.extra, on_mask).xy - 0.5) * look.mask.w;
    let weight = saturate(abs(turn.x) + abs(turn.y));
    let wind = gust(place, delay);
    let at = (place + look.direction * now() * look.flutter.x) / look.flutter.y;
    let small = read_finest(own.noise, at).r;
    let strength = wind + small * look.flutter.z * mix(wind * wind, 1.0, weight);
    return -(look.direction + turn) * look.wind.z * strength * (1.0 - uv.y);
}

/// Returns where the skin of a fish is that flops (`BendAroundOrigin` of `toon_lit_fish.shader`).
///
/// The number of a copy says from bit 8 on who holds it, and from bit 16 on when it began.
@if(FISH)
fn flopped(corner: vec3<f32>, tag: u32) -> vec3<f32> {
    // These are for a fish that was caught, or is shown with one or both hands.
    let middles = array<f32, 3>(0.35, 0.15, 0.5);
    let heads = array<f32, 3>(0.6, 0.1, 0.1);
    let way = min((tag >> 8u) & 3u, 2u);
    let middle = vec3<f32>(look.wind.x, look.wind.z * middles[way], look.wind.y);
    let along = middle.y - corner.y;
    let across = dot(corner - middle, look.second);
    let is_head = along >= 0.0;
    let start = f32(tag >> 16u) / 65536.0 * 6.2831853;
    let wave = sin(now() * 9.0 + select(0.0, 1.24, is_head) + start);
    let turn = along * select(1.0, heads[way], is_head) * wave * look.wind.w;
    let bent = vec2<f32>(along * cos(turn) - across * sin(turn), along * sin(turn) + across * cos(turn));
    let moved = corner + look.second * (bent.y - across);
    return vec3<f32>(moved.x, middle.y - bent.x, moved.z);
}

/// Returns a number of a color in the form in which light adds up.
fn linear(curved: f32) -> f32 {
    return select(pow((curved + 0.055) / 1.055, 2.4), curved / 12.92, curved <= 0.04045);
}

@vertex
fn vertex(packed: Vertex) -> VertexOutput {
    choose(packed.instance_index);
    var corner = decompress_vertex(packed, packed.instance_index);
    @if(MORPH_TARGETS) {
        let first = mesh[packed.instance_index].first_vertex_index;
        let morphs = mesh[packed.instance_index].morph_descriptor_index;
        for (var i = 0u; i < layer_count(morphs); i++) {
            let share = weight_at(i, morphs);
            if share != 0.0 {
                corner.position += share * morph_position(corner.index - first, i, morphs);
                @if(VERTEX_NORMALS)
                corner.normal += share * morph_normal(corner.index - first, i, morphs);
            }
        }
    }
    // All passes have to move corners in the same way, also with bones.
    @if(SKINNED)
    let world = skin_model(corner.joint_indices, corner.joint_weights, packed.instance_index);
    @else
    let world = get_world_from_local(packed.instance_index);
    var out: VertexOutput;
    var place = corner.position;
    @if(FISH)
    place = flopped(place, get_tag(packed.instance_index));
    out.world_position = mesh_position_local_to_world(world, vec4<f32>(place, 1.0));
    // Only what lines share is in their mesh, which is how far the curve of the game hangs down.
    @if(LINE)
    out.world_position.y += corner.uv.y * bitcast<f32>(get_tag(packed.instance_index)) * INCH;
    @if(FUR && VERTEX_COLORS)
    let length = select(corner.color.r, linear(corner.color.r), look.strands.w > 0.5);
    @if(FUR && VERTEX_COLORS && SWAYS) {
        let at = corner.uv * look.wind.y + now() * 0.025 * look.wind.z;
        let push = read_finest(own.extra, at).r * length * look.wind.x * INCH;
        // The game adds the same number to x, y and z.
        out.world_position += vec4<f32>(push, push, -push, 0.0);
    }
    @if(SWAYS && !FUR) {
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
    @if(VERTEX_NORMALS && (!PREPASS_PIPELINE || NORMAL_PREPASS_OR_DEFERRED_PREPASS)) {
        @if(SKINNED)
        out.world_normal = skin_normals(world, corner.normal);
        @else
        out.world_normal = mesh_normal_local_to_world(corner.normal, packed.instance_index);
    }
    @if(VERTEX_TANGENTS && !PREPASS_PIPELINE)
    out.world_tangent = mesh_tangent_local_to_world(world, corner.tangent, packed.instance_index);
    @if(VERTEX_COLORS)
    out.color = corner.color;
    @if(FUR && VERTEX_COLORS)
    out.color.r = length;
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
        if mix(hair, 1.0, look.strands.z) < far {
            leave_out();
        }
        color = vec4<f32>(color.rgb * mix(1.0, hair, look.strands.y), 1.0);
    }
    @if(SKIN && PREPASS_PIPELINE) {
        // Clothes cut away the skin below them, which would poke through.
        let covers = vec2<f32>(read(own.colors_1, uv).r, read(own.colors_2, uv).r);
        color.a -= dot(covers, look.strands.zw);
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

/// Returns the color of skin and ears by their mask, whose blue says how light they are.
@if(SKIN && !PREPASS_PIPELINE)
fn tanned(color: vec3<f32>, mask: vec3<f32>) -> vec3<f32> {
    // The game mixes these colors before it makes them linear.
    let skin = pow(mix(look.layers[0].rgb, look.layers[1].rgb, mask.b), vec3<f32>(2.2));
    let ear = pow(mix(look.layers[2].rgb, look.layers[3].rgb, mask.b), vec3<f32>(2.2));
    return mix(mix(color, skin, mask.r), ear, mask.g);
}

/// Returns skin in this light, which only has two shades (`ShadeToon` of `toon_lit_mouse.shader`).
@if((SKIN || FISH) && !PREPASS_PIPELINE)
fn toned(color: vec3<f32>, light: Light) -> vec3<f32> {
    let sun = min(lights.directional_lights[0].color.rgb, vec3<f32>(1.0));
    let shade = mix(sun, light.around, look.strands.y);
    return mix(shade, sun, smoothstep(0.0, 0.05, light.sun.r)) * color + light.shine;
}

/// Is a shiny fish.
@if(FISH)
struct Shining {
    /// Is the color that its skin has now.
    color: vec3<f32>,
    /// Is the light that it adds on its own.
    light: vec3<f32>,
}

/// Returns the skin of this color as it shines (`toon_lit_fish.shader`).
///
/// The first 8 bits of the number of a copy say how shiny it is now.
@if(FISH && !PREPASS_PIPELINE)
fn shimmering(in: VertexOutput, normal: vec3<f32>, color: vec3<f32>) -> Shining {
    let shiny = f32(get_tag(in.instance_index) & 0xffu) / 255.0;
    let layers = look.layers;
    let edge = 1.0 - saturate(dot(normal, to_camera(in.world_position)));
    let narrow = pow(edge, layers[0].x);
    let moved = in.uv * layers[1].x + layers[1].zw * now();
    let at = saturate(narrow + layers[0].y + (read(own.colors_2, moved).r - 0.5) * layers[1].y);
    // These colors don't repeat.
    let rainbow = read(own.colors_1, vec2<f32>(clamp(at, 0.01, 0.99), 0.5)).rgb;
    let weight = saturate(pow(edge, layers[0].z) + layers[0].w) * shiny;
    let rim = layers[2].rgb * pow(edge, layers[3].z) * layers[2].w * shiny;
    let mixed = mix(color, color * rainbow, layers[3].x * weight);
    return Shining(mixed, rainbow * narrow * layers[3].y * weight + rim);
}

/// Returns how much light of the sun comes past what is close to a pixel.
@if(!PREPASS_PIPELINE)
fn past_contact(pixel: vec2<f32>) -> f32 {
    @if(BINDLESS)
    return textureLoad(bindless_textures_2d[own.contact], vec2<i32>(pixel), 0).r;
    @else
    return textureLoad(contact, vec2<i32>(pixel), 0).r;
}

/// Returns the haze in front of something that light goes through.
///
/// The picture already has the haze in front of everything else.
@if(BLENDED && !PREPASS_PIPELINE)
fn haze_before(pixel: vec4<f32>) -> vec4<f32> {
    let on_view = (pixel.xy - view.viewport.xy) / view.viewport.zw;
    let ahead = -depth_ndc_to_view_z(pixel.z) / INCH;
    @if(BINDLESS) {
        let size = vec3<f32>(textureDimensions(bindless_textures_3d[own.haze]));
        let at = at_haze(size, on_view, ahead);
        return textureSampleLevel(
            bindless_textures_3d[own.haze], bindless_samplers_filtering[own.haze_sampler], at, 0.0,
        );
    }
    @else
    return haze_until(haze, haze_sampler, on_view, ahead);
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
    surface.contact = past_contact(in.position.xy);
    surface.roughness = look.roughness;
    surface.metalness = look.metalness;
    surface.sun_shade = look.sun_shade;
    surface.shine_shade = look.shine_shade;
    surface.brightest = look.brightest;
    @if(FUZZ) {
        // The game does not light moss at all.
        return FragmentOutput(vec4<f32>(surface.color, 1.0));
    }
    @if(UNLIT)
    return FragmentOutput(vec4<f32>(surface.color, 1.0));
    @if(PLANT)
    surface.color = dyed(paint.rgb, in);
    @if(VARIED)
    surface.color *= picked(in.instance_index);
    @if(FUR) {
        let edge = pow(1.0 - saturate(dot(normal, to_camera(in.world_position))), look.second_power);
        surface.color += look.second * saturate(edge / look.ends.x);
        @if(BUMPS && VERTEX_TANGENTS)
        surface.normal = bent(normalize(read(own.bumps, in.uv).rgb * 2.0 - 1.0), normal, in.world_tangent);
    }
    @if(BANK) {
        let bank = mixed(in);
        surface.color = bank.color;
        surface.roughness = bank.roughness;
        @if(VERTEX_TANGENTS)
        surface.normal = bent(bank.bump, normal, in.world_tangent);
    }
    @if(BUMPS && !FUR) {
        let bump = read(own.bumps, in.uv).rgb;
        surface.roughness = pow(bump.b, look.roughness_power);
        @if(VERTEX_TANGENTS)
        surface.normal = bent(unfolded(bump.rg), normal, in.world_tangent);
    }
    @if(!BANK && !PLANT && !FUR)
    surface.shade = read(own.shade, in.uv).r;
    @if(SKIN)
    let mask = read(own.extra, in.uv).rgb * vec3<f32>(look.strands.xx, 1.0);
    @if(SKIN)
    surface.color = tanned(surface.color, mask);
    @if(FISH)
    let shining = shimmering(in, normal, surface.color);
    @if(FISH)
    surface.color = shining.color;
    var light = light_on(surface);
    @if(SHINE)
    light.shine = masked(light.shine, read(own.noise, in.uv * look.shine.x).r, look.shine.y, look.shine.z);
    var color = shown(surface, light);
    @if(SKIN)
    if mask.g <= 0.5 {
        // Ears look like hair, so they keep the light of everything else.
        color = toned(surface.color, light);
    }
    @if(FISH)
    color = toned(surface.color, light) + shining.light
        + surface.color * read(own.extra, in.uv).r * look.strands.x;
    @if(BLENDED)
    color = behind_haze(color, haze_before(in.position));
    return FragmentOutput(vec4<f32>(color, look.color.a));
}
