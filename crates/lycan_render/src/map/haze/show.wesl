//! Puts haze in front of everything solid on the map, and the sky behind it.

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;
import bevy_render::view::View;
import lycan_render::map::haze::haze::{behind_haze, haze_of_sky, haze_until};
import lycan_render::map::haze::look::{Haze, on_sky};
import lycan_render::map::materials::units::INCH;

@group(0) @binding(0) var<uniform> view: View;
@group(0) @binding(1) var<uniform> haze: Haze;
@group(0) @binding(2) var sky: texture_cube<f32>;
@group(0) @binding(3) var smooth_sampler: sampler;
@group(0) @binding(4) var picture: texture_3d<f32>;
@group(0) @binding(5) var depths: texture_depth_2d;

/// Is the depth of a place that is far away in any direction.
const FAR: f32 = 1e-3;

/// Returns the place that has this depth.
fn place_at(on_view: vec2<f32>, depth: f32) -> vec3<f32> {
    let clip = vec4<f32>(on_view.x * 2.0 - 1.0, 1.0 - on_view.y * 2.0, depth, 1.0);
    let place = view.world_from_clip * clip;
    return place.xyz / place.w;
}

/// Returns light to add, and how much of what is there it hides.
@fragment
fn show(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let depth = textureLoad(depths, vec2<i32>(in.position.xy), 0);
    if depth > 0.0 {
        let place = place_at(in.uv, depth);
        let ahead = -(view.view_from_world * vec4<f32>(place, 1.0)).z / INCH;
        let there = haze_until(picture, smooth_sampler, in.uv, ahead);
        return vec4<f32>(there.rgb, 1.0 - there.a);
    }
    if haze.has_sky == 0u {
        return vec4<f32>(0.0);
    }
    let direction = normalize(place_at(in.uv, FAR) - view.world_position);
    let color = textureSampleLevel(sky, smooth_sampler, on_sky(direction), 0.0).rgb;
    return vec4<f32>(behind_haze(color, haze_of_sky(picture, smooth_sampler, in.uv)), 1.0);
}
