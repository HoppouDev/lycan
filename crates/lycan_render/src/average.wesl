//! Averages the frames of a view that rests, and bends the colors of others, which both makes edges smooth.

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;

@group(0) @binding(0) var frames: texture_2d<f32>;

/// Shows a frame that only fills a quarter of the texture, because it has half of the resolution.
@fragment
fn enlarge(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let last = vec2<i32>(textureDimensions(frames) + 1u) / 2 - 1;
    let place = in.position.xy * 0.5 - 0.5;
    let low = vec2<i32>(floor(place));
    let share = fract(place);
    var near: array<vec3<f32>, 4>;
    for (var i = 0; i < 4; i++) {
        let at = clamp(low + vec2<i32>(i & 1, i >> 1u), vec2<i32>(0), last);
        near[i] = textureLoad(frames, at, 0).rgb;
    }
    return vec4<f32>(mix(mix(near[0], near[1], share.x), mix(near[2], near[3], share.x), share.y), 1.0);
}

/// Adds a frame to the sum of the ones before. The last channel counts them.
@fragment
fn add(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    return vec4<f32>(textureLoad(frames, vec2<i32>(in.position.xy), 0).rgb, 1.0);
}

/// Shows the average of all frames.
@fragment
fn show(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let sum = textureLoad(frames, vec2<i32>(in.position.xy), 0);
    return vec4<f32>(sum.rgb / sum.a, 1.0);
}

/// Spreads colors as evenly as eyes see them, so that edges in the dark count too.
@fragment
fn bend(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let color = textureLoad(frames, vec2<i32>(in.position.xy), 0);
    return vec4<f32>(sqrt(max(color.rgb, vec3<f32>(0.0))), color.a);
}

/// Undoes what `bend` did.
@fragment
fn unbend(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let color = textureLoad(frames, vec2<i32>(in.position.xy), 0);
    return vec4<f32>(color.rgb * color.rgb, color.a);
}
