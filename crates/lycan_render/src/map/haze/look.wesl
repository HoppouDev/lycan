//! Has the values of the haze.

/// Has the same fields as `Haze` in `mod.rs`.
struct Haze {
    sun: vec3<f32>,
    strength: f32,
    low: vec3<f32>,
    start: f32,
    high: vec3<f32>,
    end: f32,
    tint: vec3<f32>,
    falloff: f32,
    has_sky: u32,
    blur: vec2<f32>,
    mist: vec3<f32>,
    plain: f32,
    glow: vec3<f32>,
    on_sky: f32,
}

/// Returns how much is hidden at a distance in inches, by haze with this start, end and falloff.
fn hidden_at(distance: f32, range: vec3<f32>) -> f32 {
    if range.y <= 0.0 {
        return 0.0;
    }
    return pow(saturate((distance - range.x) / max(range.y - range.x, 0.001)), range.z);
}

/// Returns a direction as the pictures of the sky have it.
///
/// The game has its north where the view has its back, and z points up.
fn on_sky(direction: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(direction.x, -direction.z, direction.y);
}
