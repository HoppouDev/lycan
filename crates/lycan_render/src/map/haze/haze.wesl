//! Reads the picture of the haze, which has a place for each direction and distance.
//!
//! It has the light that haze adds in between, and the share of the light behind it that is left.

/// Is how many layers the game has, which are closer together near the camera (`FOG_VOLUME_DEPTH`).
const NEAR_LAYERS: u32 = 64u;
/// Is how far ahead the first and the last of them are, in inches.
const NEAREST: f32 = 64.0;
const NEAR_END: f32 = 4096.0;
/// Is how far ahead the last layer is, because the haze for far away also needs some.
const FAR_END: f32 = 200000.0;

/// Returns how many layers there are. The last one is for the sky.
fn far_layers(picture: texture_3d<f32>) -> f32 {
    return f32(textureDimensions(picture).z - NEAR_LAYERS - 1u);
}

/// Returns how far ahead a layer of the game is in inches (`VoxelSliceZToRealDepth`).
fn near_ahead(layer: f32) -> f32 {
    let share = layer / f32(NEAR_LAYERS);
    return (NEAR_END - NEAREST) * share * share + NEAREST;
}

/// Returns how far ahead one of the layers behind them is in inches, which are `count`.
fn far_ahead(layer: f32, count: f32) -> f32 {
    return NEAR_END * pow(FAR_END / NEAR_END, layer / count);
}

/// Returns the haze at a layer, which can be between two.
fn haze_of(picture: texture_3d<f32>, smooth_sampler: sampler, on_view: vec2<f32>, layer: f32) -> vec4<f32> {
    let size = vec3<f32>(textureDimensions(picture));
    let at = clamp(vec3<f32>(on_view * size.xy, layer + 0.5), vec3<f32>(0.5), size - 0.5);
    return textureSampleLevel(picture, smooth_sampler, at / size, 0.0);
}

/// Returns the haze in front of something that is this many inches ahead.
fn haze_until(picture: texture_3d<f32>, smooth_sampler: sampler, on_view: vec2<f32>, ahead: f32) -> vec4<f32> {
    let last = f32(NEAR_LAYERS) - 1.0;
    let share = sqrt(max(ahead - NEAREST, 0.0) / (NEAR_END - NEAREST));
    let near = min(share * f32(NEAR_LAYERS) - 0.5, last);
    let count = far_layers(picture);
    let far = log(max(ahead / NEAR_END, 1.0)) / log(FAR_END / NEAR_END) * count;
    return haze_of(picture, smooth_sampler, on_view, near + min(far, count));
}

/// Returns the haze in front of the sky.
fn haze_of_sky(picture: texture_3d<f32>, smooth_sampler: sampler, on_view: vec2<f32>) -> vec4<f32> {
    return haze_of(picture, smooth_sampler, on_view, f32(textureDimensions(picture).z));
}

/// Returns a color as it looks behind haze.
fn behind_haze(color: vec3<f32>, haze: vec4<f32>) -> vec3<f32> {
    return haze.rgb + color * haze.a;
}
