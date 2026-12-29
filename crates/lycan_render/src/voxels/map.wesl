//! Blends each frame of the map into its picture.

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;
import lycan_render::map::materials::grade::{LEAST_MARK, MARK, graded};
import lycan_render::voxels::picture::{Drawn, depth_of_map, layer, map, on_map};
import lycan_render::voxels::volume::rays;

/// Returns the final color of the map in this frame.
fn map_color(pixel: vec2<i32>) -> vec4<f32> {
    let color = textureLoad(map, on_map(pixel), 0);
    let is_there = f32(color.a > 0.0);
    let own = rays.own * f32(color.a >= LEAST_MARK);
    return vec4<f32>(graded(color.rgb, rays.film, own) * is_there, is_there);
}

/// Returns how much of a pixel moves too fast to be blended, such as a drop of rain.
fn haste(pixel: vec2<i32>) -> f32 {
    let alpha = textureLoad(map, on_map(pixel), 0).a;
    let still = select(alpha, alpha / MARK, alpha > 1.0);
    return select(0.0, 1.0 - still, still > 0.0);
}

/// Blends this frame of the map into the ones before.
@fragment
fn blend_map(in: FullscreenVertexOutput) -> Drawn {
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
    return Drawn(mix(before, now, max(rays.share, haste(pixel))), depth_of_map(pixel));
}
