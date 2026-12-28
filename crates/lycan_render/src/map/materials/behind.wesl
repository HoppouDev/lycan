//! Finds what is behind something that light goes through.

import bevy_pbr::render::mesh_view_bindings::depth_prepass_texture;

/// Is less than any depth, so that nothing at all counts as very far away.
const FARTHEST: f32 = 1e-7;

/// Returns the depth of what is behind at a pixel.
fn depth_behind(pixel: vec2<f32>) -> f32 {
    let last = vec2<i32>(textureDimensions(depth_prepass_texture)) - 1;
    let at = clamp(vec2<i32>(pixel), vec2<i32>(0), last);
    return max(textureLoad(depth_prepass_texture, at, 0), FARTHEST);
}
