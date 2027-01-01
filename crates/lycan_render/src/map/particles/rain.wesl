//! Works out rain, for which each drop falls again and again to another place.
//!
//! The values are those of `ParticleRain`, `ParticleSplashing`, `ParticleRipples` and `trickle.prefab`.

import bevy_pbr::render::mesh_view_bindings::view;
import bevy_render::maths::PI_2;
import lycan_render::map::materials::units::INCH;
import lycan_render::map::particles::looks::{PICTURES, SHEET, grown, lit};

/// Is the map on which it rains, in inches with z up.
struct Look {
    /// Is the square that has heights.
    middle: vec2<f32>,
    side: f32,
    /// Is the side of the square where it rains when the camera is outside of the map.
    wide: f32,
    /// Is where one can walk.
    low: vec3<f32>,
    high: vec3<f32>,
}

/// Is the weather of this frame, with the camera in inches with z up.
struct Weather {
    eye: vec3<f32>,
    time: f32,
    /// Is how many drops fall in a second around a camera on the map.
    amount: f32,
}

/// Are the same as in `rain.rs`.
const DROPS: u32 = 24000u;
const DROPS_OF_DRIP: u32 = 40u;
const LOOP: f32 = 2.0;
const NEAR: f32 = 5317.0;
const HEAVIEST: f32 = 600.0;

const DROP: u32 = 0u;
const SPLASH: u32 = 1u;
const RING: u32 = 2u;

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
const RIPPLE_TIME: f32 = 0.75;
const RIPPLE_SIZE: f32 = 103.0;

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
    /// Is when it ends, or below 0 if there is none.
    hit: f32,
    is_on_water: bool,
    is_drip: bool,
    seed: u32,
}

/// Is a square that shows a part of a drop.
struct Drawn {
    place: vec3<f32>,
    /// Are the directions to its right and to its top, which are as long as its sides.
    right: vec3<f32>,
    up: vec3<f32>,
    uv: vec2<f32>,
    alpha: f32,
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
fn ground(place: vec2<f32>, look: Look, heights: texture_2d<f32>) -> vec2<f32> {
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

/// Returns a direction or place of the map in the view.
fn on_view(on_map: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(on_map.x, on_map.z, -on_map.y) * INCH;
}

/// Returns whether the camera is where one can walk, around which it rains then.
fn is_inside(eye: vec3<f32>, look: Look) -> bool {
    return all(eye >= look.low) && all(eye <= look.high);
}

/// Returns where a drop is now. Only the last ones drip, from their own place.
fn find(slot: u32, drip: vec3<f32>, weather: Weather, look: Look, heights: texture_2d<f32>) -> Drop {
    let eye = weather.eye;
    let turns = weather.time / LOOP + fract(f32(slot) * 0.618034);
    let seed = mixed(slot * 4096u + u32(turns)) & 0xfffffff0u;
    let time = fract(turns) * LOOP;
    if slot >= DROPS {
        let place = drip + vec3<f32>(0.0, 0.0, ABOVE);
        let below = ground(place.xy, look, heights);
        let height = min(below.x, place.z);
        let hit = min(sqrt(2.0 * (place.z - height) / FORCE), HIT);
        let count = f32(DROPS_OF_DRIP) * weather.amount / HEAVIEST;
        let is_there = f32((slot - DROPS) % DROPS_OF_DRIP) < count;
        return Drop(vec3<f32>(place.xy, height), time, select(-1.0, hit, is_there), below.y > 0.5, true, seed);
    }
    let is_near = is_inside(eye, look);
    let side = select(look.wide, NEAR, is_near);
    var place = vec2<f32>(between(0.0, side, seed, 0u), between(0.0, side, seed, 1u));
    // Drops stay in their place while the camera moves, and come back on its other side.
    let around = select(look.middle, eye.xy, is_near);
    place -= side * round((place - around) / side);
    let end = ground(place, look, heights);
    let count = weather.amount * LOOP * side * side / (NEAR * NEAR);
    let is_there = f32(slot) < count && end.x > -1e8;
    return Drop(vec3<f32>(place, end.x), time, select(-1.0, HIT, is_there), end.y > 0.5, false, seed);
}

/// Returns the drop itself.
fn falling(drop: Drop, look: Look) -> Sprite {
    let eye = camera();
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
    if is_inside(eye, look) {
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
        select(0.0, alpha, time > 0.0 && *share < 1.0),
    );
}

/// Returns the ring that a drop leaves on water.
fn rippling(drop: Drop) -> Sprite {
    let share = (drop.time - drop.hit) / RIPPLE_TIME;
    let size = grown(saturate(share)) * RIPPLE_SIZE;
    let alpha = saturate(share / 0.1) * (1.0 - smoothstep(0.1, 1.0, share)) * 0.45;
    return Sprite(
        drop.end + vec3<f32>(0.0, 0.0, 1.0),
        vec3<f32>(size, 0.0, 0.0),
        vec3<f32>(0.0, size, 0.0),
        select(0.0, alpha, drop.is_on_water),
    );
}

/// Returns the square for a part of a drop, whose corners are at 0.5 from its middle.
fn drawn(drop: Drop, part: u32, uv: vec2<f32>, look: Look) -> Drawn {
    let nothing = Drawn(vec3<f32>(0.0), vec3<f32>(0.0), vec3<f32>(0.0), uv, 0.0);
    // Without perspective, one looks at a plan of the map.
    if view.clip_from_view[3].w == 1.0 || drop.hit < 0.0 {
        return nothing;
    }
    var sprite: Sprite;
    var own = uv;
    switch part {
        case SPLASH: {
            var share: f32;
            sprite = splashing(drop, &share);
            // Its pictures go down one column after another.
            let picture = round(saturate(share) * (PICTURES - 1.0));
            own = (uv + vec2<f32>(floor(picture / SHEET), picture % SHEET)) / SHEET;
        }
        case RING: {
            sprite = rippling(drop);
        }
        default: {
            sprite = falling(drop, look);
        }
    }
    if sprite.alpha <= 0.0 {
        return nothing;
    }
    return Drawn(on_view(sprite.middle), on_view(sprite.right), on_view(sprite.up), own, sprite.alpha);
}

/// Returns the color of a part of a drop.
fn rain_color(
    part: u32,
    uv: vec2<f32>,
    alpha: f32,
    pixel: vec4<f32>,
    drop: texture_2d<f32>,
    splash: texture_2d<f32>,
    ring: texture_2d<f32>,
    own_sampler: sampler,
) -> vec4<f32> {
    let right = dpdx(uv);
    let down = dpdy(uv);
    let share = vec4<f32>(1.0, 1.0, 1.0, alpha);
    // The game lights splashes and rings, but no drops.
    switch part {
        case SPLASH: {
            return lit(textureSampleGrad(splash, own_sampler, uv, right, down) * share, pixel);
        }
        case RING: {
            return lit(textureSampleGrad(ring, own_sampler, uv, right, down) * share, pixel);
        }
        default: {
            return textureSampleGrad(drop, own_sampler, uv, right, down) * DROP_COLOR * share;
        }
    }
}
