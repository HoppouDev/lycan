//! Has the pictures that passes read, and puts light in front of the map.

import lycan_render::voxels::volume::view;

@group(0) @binding(6) var figures: texture_depth_2d;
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

/// Is the distance of a ray that hits nothing.
const NOTHING: f32 = 1e9;

/// Is how much of a figure the surface or the map hides.
const COVER: f32 = 0.6;

struct Drawn {
    @location(0) color: vec4<f32>,
    @builtin(frag_depth) depth: f32,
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

/// Puts light in front of the picture of the map.
fn over_map(light: vec4<f32>, pixel: vec2<i32>) -> vec4<f32> {
    return light + (1.0 - light.a) * textureLoad(backdrop, on_backdrop(pixel), 0);
}

/// Returns the nearest pixel that the picture of the map has, which is a single one without a map.
fn on_backdrop(pixel: vec2<i32>) -> vec2<i32> {
    return min(pixel, vec2<i32>(textureDimensions(backdrop)) - 1);
}
