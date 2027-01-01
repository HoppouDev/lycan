//! Says what the particles of each sort look like during their life.

import bevy_pbr::render::mesh_view_bindings::view;
import bevy_pbr::render::view_transformations::{depth_ndc_to_view_z, frag_coord_to_ndc, position_ndc_to_world};
import lycan_render::map::haze::haze::{behind_haze, haze_until};
import lycan_render::map::materials::behind::depth_behind;
import lycan_render::map::materials::light::{light_on, rough, shown};
import lycan_render::map::materials::units::INCH;
import lycan_render::map::particles::curve::{between, curve};
import lycan_render::map::sprites::light::light_at;

/// Is the brightest that anything gets.
const BRIGHTEST: f32 = 8.0;
/// Is the same for fireworks, which would be white otherwise, while bloom shows their color in the game.
const VIVID: f32 = 1.6;
/// Are how many pictures a splash has, and how many cells are on each side of its texture.
const PICTURES: f32 = 36.0;
const SHEET: f32 = 8.0;

/// Is how much longer than wide the line of someone who flies away is.
// Shortcut: the game blurs lines along their way instead, compare this with it once it runs.
const LONG: f32 = 1.5;
/// Is how far from what is behind them lines are as bright as anywhere, in inches.
const SOFT: f32 = 27.48;

/// Says which star one is, in the same order as `Star` in `points.rs`.
const FLASH: f32 = 0.0;
const LARGE: f32 = 1.0;
const TIP: f32 = 3.0;
/// Is for how many seconds of its way the star of an explosion is longer.
const BLUR: f32 = 0.008;

/// Is how wide the picture of a spark is for its height, which has 12 by 64 pixels.
const THIN: f32 = 12.0 / 64.0;

/// Is a particle at the shown moment.
struct Seen {
    place: vec3<f32>,
    velocity: vec3<f32>,
    /// Is how much of its life is over, from 0 to 1.
    share: f32,
    color: vec4<f32>,
    /// Are its size at the start and at the end, how much higher than wide it is, and its roll.
    shape: vec4<f32>,
    ramp: f32,
}

/// Is a square that shows a particle.
struct Drawn {
    right: vec3<f32>,
    up: vec3<f32>,
    size: vec2<f32>,
    uv: vec2<f32>,
    color: vec4<f32>,
}

/// Returns how far a splash or a ring has grown after a share of its time, which is fast at first.
fn grown(share: f32) -> f32 {
    return share * (1.8867 + share * (0.3411 * share - 1.2277));
}

/// Returns a square that looks at the camera and is turned to the left by this many radians.
fn facing(size: vec2<f32>, roll: f32, uv: vec2<f32>, color: vec4<f32>) -> Drawn {
    let right = view.world_from_view[0].xyz;
    let up = view.world_from_view[1].xyz;
    let turned = vec2<f32>(cos(roll), sin(roll));
    return Drawn(right * turned.x + up * turned.y, up * turned.x - right * turned.y, size, uv, color);
}

/// Returns a square that lies along the way of a particle and only turns around it.
fn along_way(seen: Seen, size: vec2<f32>, uv: vec2<f32>, color: vec4<f32>) -> Drawn {
    let up = normalize(seen.velocity + vec3<f32>(0.0, 1e-6, 0.0));
    let right = normalize(cross(up, view.world_position - seen.place));
    return Drawn(right, up, size, uv, color);
}

/// Shows splashes, whose pictures go down one column after another.
fn spray(seen: Seen, uv: vec2<f32>) -> Drawn {
    let share = seen.share;
    let width = mix(seen.shape.x, seen.shape.y, grown(share));
    let picture = round(share * (PICTURES - 1.0));
    let part = (uv + vec2<f32>(floor(picture / SHEET), picture % SHEET)) / SHEET;
    let peak = vec2<f32>(0.411, 0.53);
    let shown = select(
        between(peak, vec2<f32>(1.0, 0.0), share), between(vec2<f32>(0.0), peak, share), share < peak.x);
    let size = vec2<f32>(width, width * seen.shape.z);
    return facing(size, seen.shape.w, part, seen.color * vec4<f32>(1.0, 1.0, 1.0, shown));
}

/// Shows rings, which lie on the water.
fn ring(seen: Seen, uv: vec2<f32>) -> Drawn {
    let share = seen.share;
    let size = vec2<f32>(seen.shape.y * grown(share));
    let shown = smoothstep(0.0, 0.1, share) * (1.0 - smoothstep(0.1, 1.0, share));
    let color = seen.color * vec4<f32>(1.0, 1.0, 1.0, shown);
    return Drawn(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 0.0, -1.0), size, uv, color);
}

/// Shows bubbles, which burst at the end instead of fading.
fn bubble(seen: Seen, uv: vec2<f32>) -> Drawn {
    return facing(vec2<f32>(seen.shape.x), 0.0, uv, seen.color);
}

/// Shows drops, which fly in their own direction and only turn around it.
fn drop(seen: Seen, uv: vec2<f32>) -> Drawn {
    let share = seen.share;
    // Those that someone shakes off grow and shrink again.
    let there = smoothstep(0.0, 0.4, share) * (1.0 - smoothstep(0.8, 1.0, share));
    let size = vec2<f32>(seen.shape.x * mix(1.0, there, seen.ramp));
    return along_way(seen, size, uv, seen.color);
}

/// Shows sparkles, which shine at once and get dim slowly.
fn sparkle(seen: Seen, uv: vec2<f32>) -> Drawn {
    let share = seen.share;
    let bright = smoothstep(0.0, 0.2, share) * (1.0 - smoothstep(0.2, 1.0, share)) * 500.0;
    let width = smoothstep(0.0, 0.1, share) * mix(0.99, 1.0, smoothstep(0.1, 0.27, share))
        * mix(1.0, 0.82, smoothstep(0.27, 0.85, share));
    let color = vec4<f32>(vec3<f32>(bright), 0.8 * (1.0 - share * share));
    return facing(vec2<f32>(seen.shape.x * width), 0.0, uv, seen.color * color);
}

/// Returns how much is left of something that vanishes in the second half of its life.
fn left(share: f32) -> f32 {
    return select(1.0, curve(
        vec2<f32>(0.4803, 1.0), vec2<f32>(1.0, 0.0), vec2<f32>(-1.5366, -1.3123), share), share > 0.4803);
}

/// Shows the fluff of dandelions.
fn fluff(seen: Seen, uv: vec2<f32>) -> Drawn {
    let color = seen.color * vec4<f32>(1.0, 1.0, 1.0, left(seen.share));
    return facing(vec2<f32>(seen.shape.x), seen.shape.w, uv, color);
}

/// Shows lines along the way of someone who flies away.
fn line(seen: Seen, uv: vec2<f32>) -> Drawn {
    let share = seen.share;
    let early = vec2<f32>(0.1783, 1.0);
    let late = vec2<f32>(0.4803, 0.9905);
    var there = curve(vec2<f32>(0.0), early, vec2<f32>(12.7466, 0.0), share);
    there = select(there, curve(early, late, vec2<f32>(0.0, -1.5366), share), share > early.x);
    there = select(there, curve(late, vec2<f32>(1.0, 0.0), vec2<f32>(-1.5366, -1.3123), share), share > late.x);
    let thick = vec2<f32>(0.15063, 1.0);
    let thin = vec2<f32>(0.74389, 0.98043);
    var width = curve(vec2<f32>(0.0), thick, vec2<f32>(9.3333, 0.5253), share);
    width = select(width, curve(thick, thin, vec2<f32>(0.5253, -1.2672), share), share > thick.x);
    width = select(width, curve(thin, vec2<f32>(1.0, 0.0), vec2<f32>(-1.2672, -4.1481), share), share > thin.x);
    let size = vec2<f32>(1.0, LONG) * seen.shape.x * width;
    return along_way(seen, size, uv, seen.color * vec4<f32>(1.0, 1.0, 1.0, saturate(there)));
}

/// Returns how much is left of something that fades where it gets close to what is behind it.
fn soft(pixel: vec4<f32>) -> f32 {
    let apart = depth_ndc_to_view_z(pixel.z) - depth_ndc_to_view_z(depth_behind(pixel.xy));
    return saturate(apart / (SOFT * INCH));
}

/// Shows the balls of dust behind someone who slides, whose alpha says how many of their pixels are left.
fn ball(seen: Seen, uv: vec2<f32>) -> Drawn {
    let share = seen.share;
    let large = 3.0 * flared(share);
    let peak = vec2<f32>(0.07704, 1.46089);
    let small = select(
        curve(peak, vec2<f32>(1.0, 0.0), vec2<f32>(0.0, -4.3001), share),
        curve(vec2<f32>(0.0), peak, vec2<f32>(16.8749, 0.0), share), share < peak.x);
    let size = vec2<f32>(seen.shape.x * mix(large, small, seen.shape.y));
    let color = seen.color * vec4<f32>(1.0, 1.0, 1.0, left(share));
    return Drawn(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 1.0, 0.0), size, uv, color);
}

/// Returns how large the sparks and embers of fireworks are, which are there almost at once.
fn flared(share: f32) -> f32 {
    let top = vec2<f32>(0.03325, 1.0);
    return select(
        curve(top, vec2<f32>(1.0, 0.0), vec2<f32>(0.0561, -2.9153), share),
        curve(vec2<f32>(0.0), top, vec2<f32>(9.3333, 0.0561), share), share < top.x);
}

/// Shows sparks, which are as long as the way of a tenth of a second.
fn spark(seen: Seen, uv: vec2<f32>) -> Drawn {
    let full = seen.shape.x;
    let age = seen.share * seen.shape.y;
    let long = min(length(seen.velocity) * 0.1 * 0.8388 * min(age / 0.2, 1.0), full);
    let size = vec2<f32>(min(full * THIN * flared(seen.share), long), long);
    // The bright end of the picture is at its bottom, and flies ahead.
    let ahead = vec2<f32>(uv.x, 1.0 - uv.y);
    return along_way(seen, size, ahead, seen.color * vec4<f32>(1.0, 1.0, 1.0, left(seen.share)));
}

/// Shows stars that shine, which are those of a flash, of an explosion, of a smaller one or at the tip of a rocket.
fn star(seen: Seen, uv: vec2<f32>) -> Drawn {
    let share = seen.share;
    let top = vec2<f32>(0.2, 1.0);
    let end = vec2<f32>(1.0, 0.0);
    let color = seen.color * vec4<f32>(1.0, 1.0, 1.0, left(share));
    if seen.shape.y == TIP {
        return facing(vec2<f32>(seen.shape.x), seen.shape.w, uv, seen.color);
    }
    if seen.shape.y == FLASH {
        let width = select(
            curve(top, end, vec2<f32>(-1.643, -0.3596), share),
            curve(vec2<f32>(0.0, 0.43), top, vec2<f32>(9.097, -1.643), share), share < top.x);
        return facing(vec2<f32>(seen.shape.x * width), seen.shape.w, uv, color);
    }
    let slopes = select(vec2<f32>(0.0561, -2.9153), vec2<f32>(-0.377, -0.768), seen.shape.y == LARGE);
    let width = seen.shape.x * select(
        curve(top, end, slopes, share),
        curve(vec2<f32>(0.0), top, vec2<f32>(9.3333, slopes.x), share), share < top.x);
    // Shortcut: the game draws copies along the way instead, do the same if stars ever look too long.
    let long = width + length(seen.velocity) * BLUR;
    return along_way(seen, vec2<f32>(width, long), uv, color);
}

/// Shows what a rocket leaves behind.
fn ember(seen: Seen, uv: vec2<f32>) -> Drawn {
    let color = seen.color * vec4<f32>(1.0, 1.0, 1.0, left(seen.share));
    return facing(vec2<f32>(seen.shape.x * flared(seen.share)), seen.shape.w, uv, color);
}

/// Shows the light around something that shines.
// Shortcut: the game has bloom for the whole picture, drop this once lycan has it too.
fn glow(seen: Seen, uv: vec2<f32>) -> Drawn {
    let rest = 1.0 - seen.share;
    return facing(vec2<f32>(seen.shape.x), 0.0, uv, seen.color * vec4<f32>(1.0, 1.0, 1.0, rest * rest));
}

/// Shows the text over somebody with a new rank, which pops up and fades later.
fn rank(seen: Seen, uv: vec2<f32>) -> Drawn {
    let width = seen.shape.x * mix(0.3, 1.0, smoothstep(0.0, 0.05, seen.share));
    let there = 1.0 - smoothstep(0.75, 1.0, seen.share);
    let size = vec2<f32>(width, width * seen.shape.z);
    return facing(size, 0.0, uv, seen.color * vec4<f32>(1.0, 1.0, 1.0, there));
}

/// Returns how bright a round light is at a place in its square.
fn halo(uv: vec2<f32>) -> f32 {
    let away = length(uv - 0.5) * 2.0;
    return pow(saturate(1.0 - away), 2.0);
}

/// Returns a color that is not too bright to be seen, because the game has bloom for the rest.
fn visible(color: vec3<f32>, brightest: f32) -> vec3<f32> {
    return color * min(1.0, brightest / max(max(color.r, max(color.g, color.b)), 1e-4));
}

/// Returns whether a pixel of something that vanishes is still there (`SurfaceFadeDither`).
fn is_solid(pixel: vec4<f32>, alpha: f32, noise: texture_2d<f32>) -> bool {
    let at = vec2<u32>(pixel.xy) % textureDimensions(noise);
    return textureLoad(noise, at, 0).g + alpha >= 1.0 - 1.0 / 255.0;
}

/// Returns the color of a solid ball in the light of the map.
fn solid(color: vec3<f32>, pixel: vec4<f32>, normal: vec3<f32>) -> vec3<f32> {
    let place = vec4<f32>(position_ndc_to_world(frag_coord_to_ndc(pixel)), 1.0);
    var surface = rough(place, pixel.xy, normalize(normal), color);
    surface.roughness = 0.5;
    return shown(surface, light_on(surface));
}

/// Returns a color in the light of the map.
fn lit(color: vec4<f32>, pixel: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(color.rgb * light_at(position_ndc_to_world(frag_coord_to_ndc(pixel))), color.a);
}

/// Returns a color behind the haze, or nothing where something solid hides it.
///
/// Water writes its depth but hides nothing in the game, so only the prepass counts.
fn in_air(color: vec4<f32>, pixel: vec4<f32>, haze: texture_3d<f32>, haze_sampler: sampler) -> vec4<f32> {
    if pixel.z < depth_behind(pixel.xy) {
        return vec4<f32>(0.0);
    }
    let on_view = (pixel.xy - view.viewport.xy) / view.viewport.zw;
    let ahead = -depth_ndc_to_view_z(pixel.z) / INCH;
    let there = haze_until(haze, haze_sampler, on_view, ahead);
    return vec4<f32>(behind_haze(color.rgb, there), color.a);
}

/// Returns the same for something that only adds light, in front of which the haze is there already.
fn shining(color: vec4<f32>, pixel: vec4<f32>, haze: texture_3d<f32>, haze_sampler: sampler) -> vec4<f32> {
    let dark = in_air(vec4<f32>(0.0, 0.0, 0.0, color.a), pixel, haze, haze_sampler);
    let bright = in_air(color, pixel, haze, haze_sampler);
    return vec4<f32>(bright.rgb - dark.rgb, bright.a);
}
