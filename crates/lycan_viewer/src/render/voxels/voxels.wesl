//! Sends rays through the voxels, which are either a lit surface or a fog.
//!
//! Distances are in voxels, and places are counted from the lowest corner of the volume.

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;
import bevy_render::view::View;
import lycan_viewer::render::map::materials::grade::graded;

struct Rays {
    /// Is the lowest corner of the volume in meters.
    low: vec3<f32>,
    /// Is the side of a voxel in meters.
    voxel: f32,
    /// Is how many blocks the volume has on each axis.
    blocks: vec3<u32>,
    /// Is the level where the surface is, and where the fog starts.
    least: f32,
    /// Is how many bricks the textures have on each axis.
    bricks: vec3<u32>,
    /// Is the level that gets the first color.
    cold: f32,
    /// Points to the sun.
    sun: vec3<f32>,
    /// Is the level that gets the last color.
    hot: f32,
    /// Is how much light a meter of the hottest fog holds back.
    fog: f32,
    /// Counts the frames of the same picture.
    frame: u32,
    /// Is how far beside the middle of a pixel this frame looks, in pixels.
    aside: vec2<f32>,
    /// Is the length of a step through fog.
    step: f32,
    /// Is the time for a cubic meter at the level 0, and how often it doubles until the level 1.
    scale: vec2<f32>,
    /// Is how far the fog goes on in the ground in meters, because time is counted at the feet.
    deep: f32,
    /// Is the exposure, the brightness and the saturation of the map.
    film: vec3<f32>,
    /// Is how much this frame counts in the picture of the map.
    share: f32,
}

@group(0) @binding(0) var<uniform> view: View;
@group(0) @binding(1) var<uniform> rays: Rays;
@group(0) @binding(2) var<storage, read> nodes: array<u32>;
@group(0) @binding(3) var levels: texture_3d<f32>;
@group(0) @binding(4) var corners: texture_3d<f32>;
@group(0) @binding(5) var smooth_sampler: sampler;
@group(0) @binding(6) var figures: texture_depth_2d;
/// Has all colors in a row.
@group(0) @binding(7) var viridis: texture_2d<f32>;
/// Is the map in this frame, with a depth of 0 where there is nothing.
@group(0) @binding(8) var map: texture_2d<f32>;
@group(0) @binding(9) var map_depth: texture_depth_2d;
/// Is the sky, which covers nothing where it is not shown.
@group(0) @binding(10) var sky: texture_cube<f32>;

/// Is the picture from the pass before, which has the voxels without people for the last pass.
@group(1) @binding(0) var layer: texture_2d<f32>;
@group(1) @binding(1) var layer_depth: texture_depth_2d;
/// Is the last picture of the map, and where it is.
@group(1) @binding(2) var backdrop: texture_2d<f32>;
@group(1) @binding(3) var backdrop_depth: texture_depth_2d;

/// Is the side of a brick in voxels, and of a block in bricks.
const SIDE: f32 = 8.0;
/// Is the side of a brick with its border.
const BORDERED: f32 = 10.0;
/// Is the length of a step to the surface, which is short enough to not jump over thin shapes.
const STEP: f32 = 0.7;
/// Is the longest step to something that is only in the way of light, where edges are soft anyway.
const LIGHT_STEP: f32 = 1.4;
/// Is how far behind a wall a ray goes on, so that rounding can't hold it there.
const PAST: f32 = 0.01;
/// Ends rays that would go on forever because of rounding.
const MOST_STEPS: u32 = 2000u;
/// Marks a block without any time in it.
const EMPTY: u32 = 0x80000000u;
/// Is how many bits tell how far a box of empty bricks reaches in a direction, and a box of blocks.
const BRICK_BITS: u32 = 4u;
const BLOCK_BITS: u32 = 5u;
/// Is the distance of a ray that hits nothing.
const NOTHING: f32 = 1e9;

/// Is how wide the sun is, which makes the edges of shadows soft.
const SUN_SIZE: f32 = 0.06;
/// Is the light of the sun, and of the sky from all sides.
const SUN: f32 = 1.1;
const SKY: f32 = 0.5;
/// Is how much light surfaces throw back at each other.
const BOUNCE: f32 = 0.5;
/// Is how far the sky can be hidden by something in meters.
const SKY_DISTANCE: f32 = 12.0;

/// Is how much of a figure the surface or the map hides.
const COVER: f32 = 0.6;

struct Ray {
    origin: vec3<f32>,
    direction: vec3<f32>,
    /// Is 1 divided by the direction.
    inverse: vec3<f32>,
}

fn ray(origin: vec3<f32>, direction: vec3<f32>) -> Ray {
    // Without this, the inverse of zero would be infinite.
    let safe = select(direction, vec3<f32>(1e-5), abs(direction) < vec3<f32>(1e-5));
    return Ray(origin, safe, 1.0 / safe);
}

/// Returns the number of a place in a box.
fn index(place: vec3<i32>, size: vec3<i32>) -> u32 {
    return u32(place.x + size.x * (place.y + size.y * place.z));
}

/// Is a brick with time in it.
struct Brick {
    /// Is its place in the textures, counted in bricks.
    at: vec3<f32>,
    /// Is the highest level in it, or 0 when there is no brick.
    highest: f32,
    /// Is its lowest corner.
    low: vec3<f32>,
}

/// Unpacks what the nodes tell about a brick.
fn unpack(entry: u32, low: vec3<f32>) -> Brick {
    let at = vec3<u32>(entry, entry >> 8u, entry >> 16u) & vec3<u32>(255u);
    return Brick(vec3<f32>(at), f32(entry >> 24u) / 255.0, low);
}

/// Returns the brick at a place.
fn find(place: vec3<f32>) -> Brick {
    let brick = vec3<i32>(floor(place / SIDE));
    let blocks = vec3<i32>(rays.blocks);
    let block = brick >> vec3<u32>(3u);
    let low = vec3<f32>(brick) * SIDE;
    if any(brick < vec3<i32>(0)) || any(block >= blocks) {
        return unpack(0u, low);
    }
    let node = nodes[index(block, blocks)];
    if node >= EMPTY {
        return unpack(0u, low);
    }
    return unpack(nodes[node + index(brick & vec3<i32>(7), vec3<i32>(8))], low);
}

/// Returns the level at a place in a brick, or up to half of a voxel beside it.
fn level_in(brick: Brick, place: vec3<f32>) -> f32 {
    let texel = brick.at * BORDERED + 1.0 - brick.low + place;
    return textureSampleLevel(levels, smooth_sampler, texel / (vec3<f32>(rays.bricks) * BORDERED), 0.0).r;
}

fn level(place: vec3<f32>) -> f32 {
    let brick = find(place);
    if brick.highest == 0.0 {
        return 0.0;
    }
    return level_in(brick, place);
}

/// Returns the level at a place in a brick or close to it.
fn level_near(brick: Brick, place: vec3<f32>) -> f32 {
    // This is how far from its middle a brick knows everything that is blended.
    if all(abs(place - brick.low - SIDE * 0.5) <= vec3<f32>(SIDE * 0.5 + 0.5)) {
        return level_in(brick, place);
    }
    return level(place);
}

/// Returns the color for a level.
fn color_of(level: f32) -> vec3<f32> {
    let heat = saturate((level - rays.cold) / max(rays.hot - rays.cold, 1e-4));
    // The first and the last color are in the middle of their texels.
    let count = f32(textureDimensions(viridis).x);
    let at = vec2<f32>((heat * (count - 1.0) + 0.5) / count, 0.5);
    return textureSampleLevel(viridis, smooth_sampler, at, 0.0).rgb;
}

/// Returns the color for the time that people spent around a place in a brick.
fn color(brick: Brick, place: vec3<f32>) -> vec3<f32> {
    // Each corner is the middle of a texel, so nothing of other bricks is blended in.
    let texel = brick.at * 2.0 + 0.5 + saturate((place - brick.low) / SIDE);
    let around = textureSampleLevel(corners, smooth_sampler, texel / (vec3<f32>(rays.bricks) * 2.0), 0.0).r;
    return color_of(around);
}

/// Returns where a ray leaves a box.
fn leave(ray: Ray, low: vec3<f32>, high: vec3<f32>) -> f32 {
    let walls = (select(low, high, ray.direction > vec3<f32>(0.0)) - ray.origin) * ray.inverse;
    return min(walls.x, min(walls.y, walls.z));
}

/// Unpacks how far an empty box reaches in three directions, with this many bits for each.
fn reach(packed: u32, bits: u32) -> vec3<f32> {
    return vec3<f32>(vec3<u32>(packed, packed >> bits, packed >> (2u * bits)) & vec3<u32>((1u << bits) - 1u));
}

/// Returns where a ray is in the volume, which is nowhere when the end comes first.
fn range(ray: Ray) -> vec2<f32> {
    let size = vec3<f32>(rays.blocks) * SIDE * SIDE;
    let a = -ray.origin * ray.inverse;
    let b = (size - ray.origin) * ray.inverse;
    let near = min(a, b);
    let far = max(a, b);
    return vec2<f32>(
        max(max(near.x, max(near.y, near.z)), 0.0),
        min(far.x, min(far.y, far.z)) - PAST,
    );
}

/// Is the next brick on the way of a ray in which something can be seen.
struct Stop {
    /// Has no highest level when there is none left.
    brick: Brick,
    /// Is where the ray is in it, and where it leaves it.
    start: f32,
    end: f32,
}

/// Goes on to the next brick from `start` on.
///
/// Around each empty place, the nodes tell how large the box is in which there is nothing, so that the
/// ray can leave all of it at once. Bricks in which everything is below `least` are left out.
fn next(ray: Ray, start: f32, end: f32, least: f32) -> Stop {
    let blocks = vec3<i32>(rays.blocks);
    var at = start;
    for (var i = 0u; i < MOST_STEPS && at < end; i++) {
        let place = vec3<i32>(floor((ray.origin + ray.direction * at) / SIDE));
        let block = clamp(place >> vec3<u32>(3u), vec3<i32>(0), blocks - 1);
        let node = nodes[index(block, blocks)];
        // Is the empty box around the block or the brick, and the side of one of those.
        var middle = vec3<f32>(block);
        var gap = node & ~EMPTY;
        var bits = BLOCK_BITS;
        var side = SIDE * SIDE;
        if node < EMPTY {
            let entry = nodes[node + index(place & vec3<i32>(7), vec3<i32>(8))];
            middle = vec3<f32>(place);
            let brick = unpack(entry, middle * SIDE);
            if brick.highest > least {
                let out = leave(ray, brick.low, brick.low + SIDE);
                return Stop(brick, at, min(max(out, at), end));
            }
            gap = select(0u, entry, brick.highest == 0.0);
            bits = BRICK_BITS;
            side = SIDE;
        }
        let low = middle - reach(gap, bits);
        let high = middle + 1.0 + reach(gap >> (3u * bits), bits);
        let far = leave(ray, low * side, high * side);
        at = max(far, at) + PAST;
    }
    return Stop(unpack(0u, vec3<f32>(0.0)), end, end);
}

/// Is where a ray is in the solid shape.
struct Hit {
    /// Has no highest level when the ray hits nothing.
    brick: Brick,
    at: f32,
}

/// Returns where a ray with steps of this length is in the solid shape for the first time.
fn march(ray: Ray, start: f32, end: f32, length: f32) -> Hit {
    var at = start;
    for (var i = 0u; i < MOST_STEPS; i++) {
        let stop = next(ray, at, end, rays.least);
        if stop.brick.highest == 0.0 {
            return Hit(stop.brick, NOTHING);
        }
        for (at = stop.start; at < stop.end; at += length) {
            if level_in(stop.brick, ray.origin + ray.direction * at) >= rays.least {
                return Hit(stop.brick, at);
            }
        }
        at = max(at, stop.end + PAST);
    }
    return Hit(unpack(0u, vec3<f32>(0.0)), NOTHING);
}

/// Returns where the surface is exactly, when it is in the step before a hit.
fn refine(ray: Ray, hit: Hit) -> f32 {
    // Each has how far the ray is, and how much more than the least level is there.
    var out = vec2<f32>(hit.at - STEP, 0.0);
    out.y = level_near(hit.brick, ray.origin + ray.direction * out.x) - rays.least;
    var inside = vec2<f32>(hit.at, 0.0);
    inside.y = level_in(hit.brick, ray.origin + ray.direction * inside.x) - rays.least;
    var at = hit.at;
    for (var i = 0u; i < 2u && out.y < 0.0; i++) {
        // The level hardly bends within a step, so a straight line finds the place.
        at = mix(out.x, inside.x, out.y / (out.y - inside.y));
        let more = level_near(hit.brick, ray.origin + ray.direction * at) - rays.least;
        if more >= 0.0 {
            inside = vec2<f32>(at, more);
        } else {
            out = vec2<f32>(at, more);
        }
    }
    return at;
}

/// Returns the direction in which the level falls the most, at a place in a brick or close to it.
fn normal(brick: Brick, place: vec3<f32>) -> vec3<f32> {
    let by = vec2<f32>(1.0, 0.0);
    let falls = vec3<f32>(
        level_near(brick, place - by.xyy) - level_near(brick, place + by.xyy),
        level_near(brick, place - by.yxy) - level_near(brick, place + by.yxy),
        level_near(brick, place - by.yyx) - level_near(brick, place + by.yyx),
    );
    return normalize(falls + vec3<f32>(0.0, 1e-6, 0.0));
}

/// Returns two numbers from 0 to 1 that fill a square evenly over time, and differ for each pixel.
fn random(pixel: vec2<f32>, salt: u32) -> vec2<f32> {
    // This is the hash pcg3d from "Hash Functions for GPU Rendering" by Jarzynski and Olano.
    var v = vec3<u32>(vec2<u32>(pixel), salt) * 1664525u + 1013904223u;
    v.x += v.y * v.z;
    v.y += v.z * v.x;
    v.z += v.x * v.y;
    v ^= v >> vec3<u32>(16u);
    v.x += v.y * v.z;
    v.y += v.z * v.x;
    v.z += v.x * v.y;
    let first = vec2<f32>(v.xy >> vec2<u32>(8u)) / 16777216.0;
    // This is the sequence R2 by Martin Roberts, which needs far fewer frames than random numbers.
    return fract(first + f32(rays.frame) * vec2<f32>(0.7548776662, 0.5698402910));
}

/// Returns an even spread of directions.
fn sphere(random: vec2<f32>) -> vec3<f32> {
    let y = random.x * 2.0 - 1.0;
    let angle = random.y * 6.2831853;
    return vec3<f32>(vec2<f32>(cos(angle), sin(angle)) * sqrt(1.0 - y * y), y).xzy;
}

/// Returns the light at a place on the surface.
fn light(place: vec3<f32>, normal: vec3<f32>, pixel: vec2<f32>) -> vec3<f32> {
    // The first frame has no random numbers, so that nothing flickers while something moves.
    let is_first = rays.frame == 0u;
    let start = place + normal * 1.5;
    // Without any smoothing, there are shapes that are thinner than the longest step.
    let length = min(LIGHT_STEP, rays.step);
    let spread = select(sphere(random(pixel, 0u)) * SUN_SIZE, vec3<f32>(0.0), is_first);
    let to_sun = ray(start, normalize(rays.sun + spread));
    var sun = saturate(dot(normal, rays.sun));
    if sun > 0.0 && march(to_sun, 0.0, range(to_sun).y, length).at < NOTHING {
        sun = 0.0;
    }

    var sky = vec3<f32>(1.0);
    if is_first {
        for (var distance = 2.0; distance < 20.0; distance *= 2.0) {
            let near = level(place + (normal + vec3<f32>(0.0, 0.5, 0.0)) * distance);
            sky *= 1.0 - 0.3 * smoothstep(rays.least * 0.6, rays.least * 1.2, near);
        }
    } else {
        let to_sky = ray(start, normalize(normal + sphere(random(pixel, 1u))));
        let hit = march(to_sky, 0.0, min(range(to_sky).y, SKY_DISTANCE / rays.voxel), length);
        if hit.at < NOTHING {
            sky = color(hit.brick, to_sky.origin + to_sky.direction * hit.at) * BOUNCE;
        }
    }
    return vec3<f32>(sun * SUN) + sky * SKY;
}

/// Returns where a ray comes out of the solid shape, for a camera that is in it.
fn come_out(ray: Ray, start: f32, end: f32) -> f32 {
    var at = start;
    for (var i = 0u; i < MOST_STEPS && at < end; i++) {
        if level(ray.origin + ray.direction * at) < rays.least {
            break;
        }
        at += STEP;
    }
    return at;
}

/// Is a ray from the camera.
struct Sight {
    ray: Ray,
    /// Is how far it goes away from the camera with each voxel, in meters.
    away: f32,
    start: f32,
    end: f32,
}

/// Returns the ray for a place on the screen, which goes from 0 to 1.
fn sight(uv: vec2<f32>) -> Sight {
    let screen = vec4<f32>(uv * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 1.0, 1.0);
    let clipped = view.view_from_clip * screen;
    let near = clipped.xyz / clipped.w;
    // Without perspective, all rays are parallel and start at the picture instead of the eye.
    let is_flat = view.clip_from_view[3][3] == 1.0;
    let direction = select(normalize(near), vec3<f32>(0.0, 0.0, -1.0), is_flat);
    let start = select(vec3<f32>(0.0), near, is_flat);
    let origin = (view.world_from_view * vec4<f32>(start, 1.0)).xyz;
    let world = (view.world_from_view * vec4<f32>(direction, 0.0)).xyz;
    let ray = ray((origin - rays.low) / rays.voxel, world);
    let away = -direction.z * rays.voxel;
    let inside = range(ray);
    return Sight(ray, away, inside.x, inside.y);
}

/// Returns the ray for a pixel of the layer in this frame.
fn sight_aside(pixel: vec2<f32>) -> Sight {
    return sight((pixel + rays.aside) / view.main_pass_viewport.zw);
}

/// Returns the nearest pixel that the map has.
fn on_map(pixel: vec2<i32>) -> vec2<i32> {
    return clamp(pixel, vec2<i32>(0), vec2<i32>(textureDimensions(map_depth)) - 1);
}

/// Returns the depth of the map at a pixel.
fn depth_of_map(pixel: vec2<i32>) -> f32 {
    return textureLoad(map_depth, on_map(pixel), 0);
}

/// Returns how far away something with this depth is straight ahead, in meters.
fn distance_of(depth: f32) -> f32 {
    return select(NOTHING, view.clip_from_view[3][2] / depth, depth > 0.0);
}

struct Surface {
    @location(0) color: vec4<f32>,
    @builtin(frag_depth) depth: f32,
}

/// Returns the final color of the map in this frame, or of the sky where there is none.
fn map_color(pixel: vec2<i32>) -> vec4<f32> {
    let at = on_map(pixel);
    var color = textureLoad(map, at, 0);
    if color.a == 0.0 {
        let direction = sight_aside(vec2<f32>(at) + 0.5).ray.direction;
        // The game has its north where the view has its back, and z points up.
        color = textureSampleLevel(sky, smooth_sampler, vec3<f32>(direction.x, -direction.z, direction.y), 0.0);
    }
    return vec4<f32>(graded(color.rgb, rays.film) * color.a, color.a);
}

/// Blends this frame of the map into the ones before.
@fragment
fn blend_map(in: FullscreenVertexOutput) -> Surface {
    let pixel = vec2<i32>(in.position.xy);
    let now = map_color(pixel);
    var least = now;
    var highest = now;
    for (var i = 0; i < 4; i++) {
        // These are the pixels to both sides, above and below.
        let near = map_color(pixel + vec2<i32>((i - 1) % 2, (2 - i) % 2));
        least = min(least, near);
        highest = max(highest, near);
    }
    // What is not around any more has moved away, and would leave a trail.
    let before = clamp(textureLoad(layer, pixel, 0), least, highest);
    return Surface(mix(before, now, rays.share), depth_of_map(pixel));
}

/// Puts light in front of the picture of the map.
fn over_map(light: vec4<f32>, pixel: vec2<i32>) -> vec4<f32> {
    return light + (1.0 - light.a) * textureLoad(backdrop, on_backdrop(pixel), 0);
}

/// Returns the nearest pixel that the picture of the map has, which is a single one without a map.
fn on_backdrop(pixel: vec2<i32>) -> vec2<i32> {
    return min(pixel, vec2<i32>(textureDimensions(backdrop)) - 1);
}

/// Draws the surface into the layer.
@fragment
fn surface(in: FullscreenVertexOutput) -> Surface {
    let sight = sight_aside(in.position.xy);
    let behind = depth_of_map(vec2<i32>(in.position.xy));
    let end = min(sight.end, distance_of(behind) / sight.away);
    let start = come_out(sight.ray, sight.start, end);
    let hit = march(sight.ray, start, end, STEP);
    if hit.at == NOTHING {
        // This counts for the average as well, which makes edges smooth.
        return Surface(vec4<f32>(0.0), 0.0);
    }
    let at = refine(sight.ray, hit);
    let place = sight.ray.origin + sight.ray.direction * at;
    let normal = normal(hit.brick, place);
    let lit = color(hit.brick, place) * light(place, normal, in.position.xy);
    // The depth is 1 at the near plane and 0 infinitely far away.
    return Surface(vec4<f32>(lit, 1.0), view.clip_from_view[3][2] / (at * sight.away));
}

/// Returns the depth of the surface or of the map, whichever is nearer.
fn solid_depth(pixel: vec2<i32>) -> f32 {
    return max(textureLoad(layer_depth, pixel, 0), textureLoad(backdrop_depth, on_backdrop(pixel), 0));
}

/// Shows the surface where no figure is in front of it.
@fragment
fn show_surface(in: FullscreenVertexOutput) -> Surface {
    let pixel = vec2<i32>(in.position.xy);
    let lit = over_map(textureLoad(layer, pixel, 0), pixel);
    if lit.a == 0.0 {
        discard;
    }
    // At an edge, the last frame may have looked past the surface, but the pixels around it know.
    var depth = solid_depth(pixel);
    if depth == 0.0 {
        let last = vec2<i32>(textureDimensions(layer_depth)) - 1;
        for (var i = 0; i < 9; i++) {
            depth = max(depth, solid_depth(clamp(pixel + vec2<i32>(i % 3, i / 3) - 1, vec2<i32>(0), last)));
        }
    }
    // Someone behind the surface shines through, because people often stand in it.
    let cover = select(1.0, COVER, textureLoad(figures, pixel, 0) > 0.0);
    return Surface(lit * cover, depth);
}

/// Is how much light can differ between rays that are 4 pixels apart.
///
/// With more, the pixels in between need rays of their own.
/// It is the square root of light, as that is close to how bright something looks.
const SAME_OF_4: f32 = 4.0 / 255.0;
/// Is the same for rays that are 2 pixels apart.
const SAME_OF_2: f32 = 8.0 / 255.0;

/// Is how much farther the map can be at a pixel than between the rays around it, in meters.
///
/// With more, the pixel needs a ray of its own.
const SAME_DISTANCE: f32 = 0.1;

/// Returns the fog at a pixel by the rays around it, unless they differ too much.
///
/// They are 2 pixels apart, and `apart` pixels in the picture of the map.
fn blend(in: FullscreenVertexOutput, most: f32, apart: i32) -> vec4<f32> {
    let pixel = vec2<i32>(in.position.xy);
    let low = pixel >> vec2<u32>(1u);
    let near = textureLoad(layer, low, 0);
    let is_between = (pixel & vec2<i32>(1)) == vec2<i32>(1);
    if !any(is_between) {
        return near;
    }
    let right = textureLoad(layer, low + vec2<i32>(1, 0), 0);
    let below = textureLoad(layer, low + vec2<i32>(0, 1), 0);
    let across = textureLoad(layer, low + vec2<i32>(1, 1), 0);
    let least = sqrt(min(min(near, right), min(below, across)));
    let highest = sqrt(max(max(near, right), max(below, across)));
    if any(highest.rgb - least.rgb > vec3<f32>(most)) {
        discard;
    }
    let share = select(vec2<f32>(0.0), vec2<f32>(0.5), is_between);
    // The depth of something flat changes evenly over the picture, unlike its distance.
    let depths = vec4<f32>(
        depth_of_map(low * apart),
        depth_of_map((low + vec2<i32>(1, 0)) * apart),
        depth_of_map((low + vec2<i32>(0, 1)) * apart),
        depth_of_map((low + 1) * apart),
    );
    let across_low = mix(depths.xz, depths.yw, share.x);
    let expected = mix(across_low.x, across_low.y, share.y);
    let here = depth_of_map(pixel * (apart / 2));
    let is_flat = abs(here - expected) * view.clip_from_view[3][2] <= SAME_DISTANCE * here * expected;
    // Without any fog around it, there is none in front of something that is nearer.
    let is_clear = highest.a == 0.0 && here >= min(min(depths.x, depths.y), min(depths.z, depths.w));
    if !is_flat && !is_clear {
        discard;
    }
    return mix(mix(near, right, share.x), mix(below, across, share.x), share.y);
}

/// Fills every second pixel in both directions where no more rays are needed, and leaves out others.
///
/// This is not a part of [`fog_of_2`], because the graphics card finishes neighbors together. All of
/// them would take as long as those with a ray.
@fragment
fn blend_of_4(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    return blend(in, SAME_OF_4, 4);
}

/// Fills the layer where no more rays are needed, and leaves out other pixels.
@fragment
fn blend_of_2(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    return blend(in, SAME_OF_2, 2);
}

/// Returns after which share of a step the rays of this frame look first.
fn first_share() -> f32 {
    // The golden ratio spreads the starts of all frames evenly over a step.
    return fract(0.5 + f32(rays.frame) * 0.618034);
}

/// Returns the fog behind a pixel in this frame of the layer.
fn glow_aside(pixel: vec2<f32>) -> vec4<f32> {
    let distance = distance_of(depth_of_map(vec2<i32>(pixel)));
    return glow(sight_aside(pixel), first_share(), distance + rays.deep);
}

/// Draws the fog for every fourth pixel in both directions.
@fragment
fn fog_of_4(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    return glow_aside(floor(in.position.xy) * 4.0 + 0.5);
}

/// Draws the fog for every second pixel in both directions, where it is not filled yet.
@fragment
fn fog_of_2(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    return glow_aside(floor(in.position.xy) * 2.0 + 0.5);
}

/// Draws the fog into the layer, where it is not filled yet.
@fragment
fn fog(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    return glow_aside(in.position.xy);
}

/// Shows the fog and the map, which end where a figure is.
@fragment
fn show_fog(in: FullscreenVertexOutput) -> Surface {
    let pixel = vec2<i32>(in.position.xy);
    let depth = textureLoad(figures, pixel, 0);
    let behind = textureLoad(backdrop_depth, on_backdrop(pixel), 0);
    if depth > 0.0 && depth >= behind {
        return Surface(glow(sight(in.uv), 0.5, distance_of(depth)), depth);
    }
    // Someone behind the map shines through, or nobody would know that they are there.
    let cover = select(1.0, COVER, depth > 0.0);
    return Surface(over_map(textureLoad(layer, pixel, 0), pixel) * cover, behind);
}

/// Returns the light of the fog up to a distance in meters straight ahead, and how much it hides.
///
/// The ray first looks after this share of a step.
fn glow(sight: Sight, share: f32, distance: f32) -> vec4<f32> {
    let ray = sight.ray;
    let first = sight.start + rays.step * share;
    // Each look stands for half of a step on both sides, but there is nothing behind the volume.
    let last = min(sight.end, distance / sight.away + rays.step * 0.5);
    var glow = vec3<f32>(0.0);
    var clear = 1.0;
    // Counts the steps from the start, so that neighbors always look at the same distances.
    var step = 0.0;
    var at = first;
    for (var i = 0u; i < MOST_STEPS && clear > 0.01; i++) {
        let stop = next(ray, at, last, rays.least);
        if stop.brick.highest == 0.0 {
            break;
        }
        // Rounding must not leave out a step that is exactly at the start.
        step = max(step, ceil((stop.start - first) / rays.step - 0.001));
        for (at = first + step * rays.step; at < stop.end; at = first + step * rays.step) {
            let place = ray.origin + ray.direction * at;
            let heat = (level_in(stop.brick, place) - rays.least) / (1.0 - rays.least);
            if heat > 0.0 {
                let length = min(rays.step, last - at);
                let hidden = 1.0 - exp(-heat * heat * rays.fog * rays.voxel * length);
                glow += clear * hidden * color(stop.brick, place);
                clear *= 1.0 - hidden;
            }
            step += 1.0;
        }
        at = max(at, stop.end + PAST);
    }
    return vec4<f32>(glow, 1.0 - clear);
}

/// Is how much more than the least level a column needs to hide what is behind it.
const EDGE: f32 = 0.05;

/// Returns the seconds for a square meter in the whole column that a ray goes through.
fn column(sight: Sight) -> f32 {
    let ray = sight.ray;
    let first = sight.start + rays.step * first_share();
    var seconds = 0.0;
    var step = 0.0;
    var at = first;
    for (var i = 0u; i < MOST_STEPS; i++) {
        let stop = next(ray, at, sight.end, 0.0);
        if stop.brick.highest == 0.0 {
            break;
        }
        step = max(step, ceil((stop.start - first) / rays.step - 0.001));
        for (at = first + step * rays.step; at < stop.end; at = first + step * rays.step) {
            let level = level_in(stop.brick, ray.origin + ray.direction * at);
            if level > 0.0 {
                seconds += rays.scale.x * exp2(level * rays.scale.y);
            }
            step += 1.0;
        }
        at = max(at, stop.end + PAST);
    }
    return seconds * rays.step * rays.voxel;
}

/// Draws the time of whole columns into the layer, for a view from above.
@fragment
fn flat(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let seconds = column(sight_aside(in.position.xy));
    // Nothing is left of a column without any time, whose logarithm would be infinite.
    let level = log2(max(seconds, 1e-9) / rays.scale.x) / rays.scale.y;
    let cover = saturate((level - rays.least) / EDGE);
    return vec4<f32>(color_of(level), 1.0) * cover;
}

/// Shows the columns behind figures, who stand on them like on a map.
@fragment
fn show_flat(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(in.position.xy);
    if textureLoad(figures, pixel, 0) > 0.0 {
        discard;
    }
    return over_map(textureLoad(layer, pixel, 0), pixel);
}
