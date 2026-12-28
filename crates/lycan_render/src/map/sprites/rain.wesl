//! Shows rain, for which each drop falls again and again to another place.
//!
//! The values are those of `ParticleRain`, `ParticleSplashing`, `ParticleRipples` and `trickle.prefab`.

import bevy_pbr::render::mesh_view_bindings::{globals, lights, view};
import bevy_pbr::render::shadows::fetch_directional_shadow;
import bevy_pbr::render::view_transformations::{depth_ndc_to_view_z, position_world_to_clip};
import bevy_render::maths::PI_2;
import lycan_render::map::haze::haze::{behind_haze, haze_until};
import lycan_render::map::materials::units::INCH;

struct Look {
    middle: vec2<f32>,
    side: f32,
    wide: f32,
    low: vec3<f32>,
    amount: f32,
    high: vec3<f32>,
    has_splash: u32,
    has_ripple: u32,
    drips: array<vec4<f32>, 32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> look: Look;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var drop_picture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var picture_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var splash_picture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var ripple_picture: texture_2d<f32>;
/// Has the height of the map, and 1 where that is water.
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var heights: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(6) var haze: texture_3d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(7) var haze_sampler: sampler;

/// Are the same as in `rain.rs`.
const DROPS: u32 = 24000u;
const DROPS_OF_DRIP: u32 = 40u;
const PARTS: u32 = 3u;
const LOOP: f32 = 2.0;
const NEAR: f32 = 5317.0;
const HEAVIEST: f32 = 600.0;

const DROP: u32 = 0u;
const SPLASH: u32 = 1u;
const RIPPLE: u32 = 2u;

/// Is after how many seconds each drop ends, which leaves the rest for its splash and its ring.
const HIT: f32 = 1.2;
/// Is how many inches above the camera drops begin, and on how many of them they appear.
const TOP: f32 = 1500.0;
const APPEARING: f32 = 400.0;
const DROP_COLOR: vec4<f32> = vec4<f32>(0.79535, 0.9045, 1.0, 0.74);
/// Is how fast drops that drip get faster, in inches per second and second.
const FORCE: f32 = 2000.0;
/// Is how many inches above its place a drip begins.
const ABOVE: f32 = 9.0;
/// Is how fast splashes come back down.
const SPLASH_FORCE: f32 = 200.0;
/// Is when a splash is brightest, as a part of its time.
const PEAK: f32 = 0.41;
/// Are how many pictures a splash has, and how many cells are on each side of its texture.
const PICTURES: f32 = 36.0;
const SHEET: f32 = 8.0;
const RIPPLE_TIME: f32 = 0.75;
const RIPPLE_SIZE: f32 = 103.0;

struct Corner {
    @builtin(position) position: vec4<f32>,
    @location(0) place: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) @interpolate(flat) alpha: f32,
    @location(3) @interpolate(flat) part: u32,
}

/// Is a flat picture in inches with z up.
struct Sprite {
    middle: vec3<f32>,
    /// Are the directions to its right and to its top, which are as long as its sides.
    right: vec3<f32>,
    up: vec3<f32>,
    alpha: f32,
}

/// Is a drop on its way.
struct Drop {
    /// Is where it ends.
    end: vec3<f32>,
    /// Is for how many seconds it has been falling.
    time: f32,
    /// Is when it ends.
    hit: f32,
    is_on_water: bool,
    is_drip: bool,
    seed: u32,
}

/// Returns a number that looks random, but is always the same for the same input.
fn mixed(input: u32) -> u32 {
    let state = input * 747796405u + 2891336453u;
    let word = ((state >> ((state >> 28u) + 4u)) ^ state) * 277803737u;
    return (word >> 22u) ^ word;
}

/// Returns a random number between two others.
fn between(low: f32, high: f32, seed: u32, number: u32) -> f32 {
    return mix(low, high, f32(mixed(seed + number)) / 4294967296.0);
}

/// Returns how high the map is somewhere, and whether that is water.
fn ground(place: vec2<f32>) -> vec2<f32> {
    let on_grid = (place - look.middle) / look.side + 0.5;
    if any(on_grid < vec2<f32>(0.0)) || any(on_grid >= vec2<f32>(1.0)) {
        return vec2<f32>(-1e9, 0.0);
    }
    return textureLoad(heights, vec2<i32>(on_grid * vec2<f32>(textureDimensions(heights))), 0).rg;
}

/// Returns where the camera is, in inches with z up.
fn camera() -> vec3<f32> {
    let place = view.world_position / INCH;
    return vec3<f32>(place.x, -place.z, place.y);
}

/// Returns a direction with z up.
fn on_map(direction: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(direction.x, -direction.z, direction.y);
}

/// Returns whether the camera is where one can walk, around which it rains then.
fn is_inside(eye: vec3<f32>) -> bool {
    return all(eye >= look.low) && all(eye <= look.high);
}

/// Returns where a drop is now, and whether there is one.
fn find(slot: u32, eye: vec3<f32>, found: ptr<function, Drop>) -> bool {
    let turns = globals.time / LOOP + fract(f32(slot) * 0.618034);
    let seed = mixed(slot * 4096u + u32(turns)) & 0xfffffff0u;
    let time = fract(turns) * LOOP;
    if slot >= DROPS {
        let place = look.drips[(slot - DROPS) / DROPS_OF_DRIP].xyz + vec3<f32>(0.0, 0.0, ABOVE);
        let below = ground(place.xy);
        let height = min(below.x, place.z);
        let hit = min(sqrt(2.0 * (place.z - height) / FORCE), HIT);
        *found = Drop(vec3<f32>(place.xy, height), time, hit, below.y > 0.5, true, seed);
        let count = f32(DROPS_OF_DRIP) * look.amount / HEAVIEST;
        return f32((slot - DROPS) % DROPS_OF_DRIP) < count;
    }
    let is_near = is_inside(eye);
    let side = select(look.wide, NEAR, is_near);
    var place = vec2<f32>(between(0.0, side, seed, 0u), between(0.0, side, seed, 1u));
    // Drops stay in their place while the camera moves, and come back on its other side.
    let around = select(look.middle, eye.xy, is_near);
    place -= side * round((place - around) / side);
    let end = ground(place);
    *found = Drop(vec3<f32>(place, end.x), time, HIT, end.y > 0.5, false, seed);
    let count = look.amount * LOOP * side * side / (NEAR * NEAR);
    return f32(slot) < count && end.x > -1e8;
}

/// Returns how far a splash or a ring has grown after a share of its time, which is fast at first.
fn grown(share: f32) -> f32 {
    return share * (1.8867 + share * (0.3411 * share - 1.2277));
}

/// Returns the drop itself.
fn falling(drop: Drop, eye: vec3<f32>) -> Sprite {
    let seed = drop.seed;
    let left = drop.hit - drop.time;
    let right = normalize(vec3<f32>(on_map(view.world_from_view[0].xyz).xy, 0.0));
    if drop.is_drip {
        let size = between(15.0, 20.0, seed, 2u);
        let fallen = 0.5 * FORCE * (drop.hit * drop.hit - drop.time * drop.time);
        let middle = drop.end + vec3<f32>(0.0, 0.0, fallen);
        return Sprite(middle, right * size, vec3<f32>(0.0, 0.0, size), select(0.0, 1.0, left > 0.0));
    }
    let size = between(20.0, 30.0, seed, 2u);
    let height = size * (1.0 + between(0.5, 0.6, seed, 3u));
    let above = left * between(4000.0, 5000.0, seed, 4u) + height * 0.5;
    let middle = drop.end + vec3<f32>(0.0, 0.0, above);
    var alpha = select(0.0, smoothstep(0.0, 0.1, drop.time), left > 0.0);
    if is_inside(eye) {
        alpha *= saturate((eye.z + TOP - middle.z) / APPEARING);
    }
    return Sprite(middle, right * size, vec3<f32>(0.0, 0.0, height), alpha);
}

/// Returns the splash where a drop ended, and which of its pictures shows.
fn splashing(drop: Drop, share: ptr<function, f32>) -> Sprite {
    let seed = drop.seed;
    let time = drop.time - drop.hit;
    *share = time / between(0.27, 0.4, seed, 5u);
    let size = mix(7.23, 25.06, grown(saturate(*share))) * 3.09;
    let height = size * (1.0 + between(0.0, 2.0, seed, 7u));
    let roll = between(-PI_2 / 36.0, PI_2 / 36.0, seed, 8u);
    let right = on_map(view.world_from_view[0].xyz);
    let up = on_map(view.world_from_view[1].xyz);
    let speed = vec3<f32>(
        between(-10.0, 10.0, seed, 9u), between(-10.0, 10.0, seed, 10u), between(42.0, 62.0, seed, 11u));
    let middle = drop.end + speed * time - vec3<f32>(0.0, 0.0, 0.5 * SPLASH_FORCE * time * time);
    let shown = smoothstep(0.0, PEAK, *share) * (1.0 - smoothstep(PEAK, 1.0, *share));
    let alpha = shown * 0.53 * between(0.028, 0.824, seed, 12u) * 0.27;
    return Sprite(
        middle,
        (right * cos(roll) + up * sin(roll)) * size,
        (up * cos(roll) - right * sin(roll)) * height,
        select(0.0, alpha, time > 0.0 && *share < 1.0 && look.has_splash == 1u),
    );
}

/// Returns the ring that a drop leaves on water.
fn rippling(drop: Drop) -> Sprite {
    let share = (drop.time - drop.hit) / RIPPLE_TIME;
    let size = grown(saturate(share)) * RIPPLE_SIZE;
    let is_there = drop.is_on_water && look.has_ripple == 1u;
    let alpha = saturate(share / 0.1) * (1.0 - smoothstep(0.1, 1.0, share)) * 0.45;
    return Sprite(
        drop.end + vec3<f32>(0.0, 0.0, 1.0),
        vec3<f32>(size, 0.0, 0.0),
        vec3<f32>(0.0, size, 0.0),
        select(0.0, alpha, is_there),
    );
}

@vertex
fn vertex(@location(0) corner: vec3<f32>) -> Corner {
    var out: Corner;
    let number = u32(corner.z);
    let slot = number / PARTS;
    out.part = number % PARTS;
    let eye = camera();
    var drop: Drop;
    // Without perspective, one looks at a plan of the map.
    if view.clip_from_view[3].w == 1.0 || !find(slot, eye, &drop) {
        return out;
    }
    var sprite: Sprite;
    out.uv = vec2<f32>(corner.x + 0.5, 0.5 - corner.y);
    switch out.part {
        case SPLASH: {
            var share: f32;
            sprite = splashing(drop, &share);
            // Its pictures go down one column after another.
            let picture = round(saturate(share) * (PICTURES - 1.0));
            out.uv = (out.uv + vec2<f32>(floor(picture / SHEET), picture % SHEET)) / SHEET;
        }
        case RIPPLE: {
            sprite = rippling(drop);
        }
        default: {
            sprite = falling(drop, eye);
        }
    }
    if sprite.alpha <= 0.0 {
        return out;
    }
    let place = sprite.middle + sprite.right * corner.x + sprite.up * corner.y;
    out.place = vec3<f32>(place.x, place.z, -place.y) * INCH;
    out.position = position_world_to_clip(out.place);
    out.alpha = sprite.alpha;
    return out;
}

/// Returns the light that falls on something from all sides.
fn light_at(place: vec3<f32>, pixel: vec2<f32>) -> vec3<f32> {
    var light = lights.ambient_color.rgb;
    if lights.n_directional_lights > 0u {
        let ahead = (view.view_from_world * vec4<f32>(place, 1.0)).z;
        light += lights.directional_lights[0].color.rgb
            * fetch_directional_shadow(0u, vec4<f32>(place, 1.0), vec3<f32>(0.0, 1.0, 0.0), ahead, pixel);
    }
    return light;
}

@fragment
fn fragment(in: Corner) -> @location(0) vec4<f32> {
    let right = dpdx(in.uv);
    let down = dpdy(in.uv);
    var color: vec4<f32>;
    switch in.part {
        case SPLASH: {
            color = textureSampleGrad(splash_picture, picture_sampler, in.uv, right, down);
        }
        case RIPPLE: {
            color = textureSampleGrad(ripple_picture, picture_sampler, in.uv, right, down);
        }
        default: {
            color = textureSampleGrad(drop_picture, picture_sampler, in.uv, right, down) * DROP_COLOR;
        }
    }
    // The game lights splashes and rings, but no drops.
    if in.part != DROP {
        color = vec4<f32>(color.rgb * light_at(in.place, in.position.xy), color.a);
    }
    let on_view = (in.position.xy - view.viewport.xy) / view.viewport.zw;
    let ahead = -depth_ndc_to_view_z(in.position.z) / INCH;
    let there = haze_until(haze, haze_sampler, on_view, ahead);
    return vec4<f32>(behind_haze(color.rgb, there), color.a * in.alpha);
}
