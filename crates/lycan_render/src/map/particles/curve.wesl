//! Follows the curves of the game.

/// Returns the height between two points of a curve that is flat at both of them.
fn between(one: vec2<f32>, other: vec2<f32>, at: f32) -> f32 {
    return mix(one.y, other.y, smoothstep(one.x, other.x, at));
}

/// Returns the height between two points of a curve that leaves the first and reaches the second with these slopes.
fn curve(one: vec2<f32>, other: vec2<f32>, slopes: vec2<f32>, at: f32) -> f32 {
    let wide = other.x - one.x;
    let share = saturate((at - one.x) / wide);
    let rest = 1.0 - share;
    return between(one, other, at) + wide * share * rest * (slopes.x * rest - slopes.y * share);
}
