//! Enlarges frames with a lower resolution, bends the colors of all for SMAA, and shows them.

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;
import lycan_render::finish::dithered;

@group(0) @binding(0) var frames: texture_2d<f32>;
/// Is how many pixels of the texture are drawn, which start in its upper left corner.
@group(0) @binding(1) var<uniform> drawn: vec2<u32>;

/// Returns the color at a pixel of the whole texture, blended from the four nearest ones that are drawn.
fn enlarged(pixel: vec2<f32>) -> vec4<f32> {
    let last = vec2<i32>(drawn) - 1;
    let place = pixel * vec2<f32>(drawn) / vec2<f32>(textureDimensions(frames)) - 0.5;
    let low = vec2<i32>(floor(place));
    let share = fract(place);
    var near: array<vec4<f32>, 4>;
    for (var i = 0; i < 4; i++) {
        let at = clamp(low + vec2<i32>(i & 1, i >> 1u), vec2<i32>(0), last);
        near[i] = textureLoad(frames, at, 0);
    }
    return mix(mix(near[0], near[1], share.x), mix(near[2], near[3], share.x), share.y);
}

/// Fills the whole texture, which smooth edges need.
@fragment
fn enlarge(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    return vec4<f32>(enlarged(in.position.xy).rgb, 1.0);
}

/// Shows a picture of which only some pixels are drawn.
@fragment
fn plain_enlarged(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let color = enlarged(in.position.xy);
    return vec4<f32>(dithered(color.rgb, in.position.xy), color.a);
}

/// Spreads colors as evenly as eyes see them, so that edges in the dark count too.
@fragment
fn bend(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let color = textureLoad(frames, vec2<i32>(in.position.xy), 0);
    return vec4<f32>(sqrt(max(color.rgb, vec3<f32>(0.0))), color.a);
}

/// Shows the finished picture.
@fragment
fn plain(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let color = textureLoad(frames, vec2<i32>(in.position.xy), 0).rgb;
    return vec4<f32>(dithered(color, in.position.xy), 1.0);
}

/// Shows it after it undid what `bend` did.
@fragment
fn unbend(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let color = textureLoad(frames, vec2<i32>(in.position.xy), 0).rgb;
    return vec4<f32>(dithered(color * color, in.position.xy), 1.0);
}
