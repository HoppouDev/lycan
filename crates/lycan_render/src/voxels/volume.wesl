//! Has the voxels, and finds the levels and the colors in them.
//!
//! Distances are in voxels, and places are counted from the lowest corner of the volume.

import bevy_render::view::View;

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
    /// Is how much of their own colors marked pixels keep, and the exposure of those.
    own: vec2<f32>,
    /// Is where haze that hides those starts and ends in inches, and its falloff.
    haze: vec3<f32>,
}

@group(0) @binding(0) var<uniform> view: View;
@group(0) @binding(1) var<uniform> rays: Rays;
@group(0) @binding(2) var<storage, read> nodes: array<u32>;
@group(0) @binding(3) var levels: texture_3d<f32>;
@group(0) @binding(4) var corners: texture_3d<f32>;
@group(0) @binding(5) var smooth_sampler: sampler;
/// Has all colors in a row.
@group(0) @binding(7) var viridis: texture_2d<f32>;

/// Is the side of a brick in voxels, and of a block in bricks.
const SIDE: f32 = 8.0;
/// Is the side of a brick with its border.
const BORDERED: f32 = 10.0;

/// Marks a block without any time in it.
const EMPTY: u32 = 0x80000000u;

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
