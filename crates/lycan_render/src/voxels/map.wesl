//! Gives the picture of the map its final colors.

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;
import lycan_render::finish::dithered;
import lycan_render::map::haze::look::hidden_at;
import lycan_render::map::materials::grade::{MARK, graded};
import lycan_render::map::materials::units::INCH;
import lycan_render::voxels::picture::{Drawn, depth_of_map, distance_of, map, on_map};
import lycan_render::voxels::volume::{rays, view};

/// Returns how much of the map at a pixel is behind haze.
fn hidden(pixel: vec2<i32>) -> f32 {
    let on_view = (vec2<f32>(pixel) + 0.5) / vec2<f32>(textureDimensions(map));
    let clip = vec4<f32>(on_view.x * 2.0 - 1.0, 1.0 - on_view.y * 2.0, 1.0, 1.0);
    let near = view.view_from_clip * clip;
    let stretch = length(near.xyz) / abs(near.z);
    return hidden_at(distance_of(depth_of_map(pixel)) * stretch / INCH, rays.haze);
}

/// Returns the final color of the map at a pixel.
fn map_color(pixel: vec2<i32>) -> vec4<f32> {
    let color = textureLoad(map, on_map(pixel), 0);
    let is_there = f32(color.a > 0.0);
    var own = rays.own * f32(color.a >= MARK);
    // In haze, nothing keeps its own color.
    own.x *= 1.0 - hidden(pixel);
    return vec4<f32>(graded(color.rgb, rays.film, own) * is_there, is_there);
}

/// Draws the map with its final colors.
@fragment
fn draw_map(in: FullscreenVertexOutput) -> Drawn {
    let pixel = vec2<i32>(in.position.xy);
    return Drawn(map_color(pixel), depth_of_map(pixel));
}

/// Draws it right away as the user sees it, for a view without anything else.
@fragment
fn show_map(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let color = map_color(vec2<i32>(in.position.xy));
    return vec4<f32>(dithered(color.rgb, in.position.xy), color.a);
}
