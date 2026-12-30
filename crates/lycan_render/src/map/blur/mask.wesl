//! Copies the picture behind glass and water, without what is in front of them.
//!
//! This is `framecopy_mask_cs.shader` of the game.

/// Has the same fields as `Before` in `mod.rs`, which explains them.
struct Before {
    clip_from_clip: mat4x4<f32>,
    is_new: u32,
}

@group(0) @binding(0) var<uniform> before: Before;
@group(0) @binding(1) var seen: texture_2d<f32>;
@group(0) @binding(2) var depths: texture_depth_2d;
/// Has the depth of the nearest glass or water, or 0 without any.
@group(0) @binding(3) var covers: texture_depth_2d;
/// Is half as large as the picture, and still has what the last frame left there.
@group(0) @binding(4) var last: texture_2d<f32>;
@group(0) @binding(5) var onto: texture_storage_2d<rgba16float, write>;

/// Is the most light that is kept from the last frame.
const BRIGHTEST: f32 = 4.0;

/// Returns where a pixel with this depth was in the last frame, in pixels.
fn earlier(pixel: vec2<u32>, size: vec2<f32>, depth: f32) -> vec2<f32> {
    let on_view = vec2<f32>(pixel) / size;
    let clip = vec4<f32>(on_view.x * 2.0 - 1.0, 1.0 - on_view.y * 2.0, depth, 1.0);
    let there = before.clip_from_clip * clip;
    if there.w <= 0.0 {
        return vec2<f32>(-1.0);
    }
    return (there.xy / there.w * vec2<f32>(0.5, -0.5) + 0.5) * size + 0.5;
}

@compute @workgroup_size(8, 8)
fn mask(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(onto);
    if any(id.xy >= size) {
        return;
    }
    let share = (vec2<f32>(id.xy) + 0.5) / vec2<f32>(size);
    let cover = textureLoad(covers, vec2<u32>(share * vec2<f32>(textureDimensions(covers))), 0);
    // Nearer places have a higher depth.
    if before.is_new == 0u && cover < textureLoad(depths, id.xy, 0) {
        let source = earlier(id.xy, vec2<f32>(size), cover);
        if all(source >= vec2<f32>(0.0)) && all(source < vec2<f32>(size)) {
            let inside = min(vec2<u32>(source / 2.0), textureDimensions(last) - 1u);
            let color = textureLoad(last, inside, 0).rgb;
            textureStore(onto, id.xy, vec4<f32>(clamp(color, vec3<f32>(0.0), vec3<f32>(BRIGHTEST)), 1.0));
            return;
        }
    }
    textureStore(onto, id.xy, vec4<f32>(textureLoad(seen, id.xy, 0).rgb, 1.0));
}
