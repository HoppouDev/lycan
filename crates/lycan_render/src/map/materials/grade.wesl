//! Turns the light of the map into colors like the game does.
//!
//! This is its AgX with the look "Punchy" and its `ColorAdjustments`. The AgX of Bevy has no such look.
//! Characters keep about half of their own colors, for which their pixels carry a mark.

/// Is the alpha of a pixel with that mark (`TONEMAP_EXEMPT_SENTINEL`).
const MARK: f32 = 16384.0;
/// Is the least alpha that still counts as one, because something in front can lower it.
const LEAST_MARK: f32 = 1024.0;

/// Are the numbers of the shader of the game, for which light comes from the left as a row.
const INSET: mat3x3<f32> = mat3x3<f32>(
    vec3<f32>(0.856627153315983, 0.137318972929847, 0.11189821299995),
    vec3<f32>(0.0951212405381588, 0.761241990602591, 0.0767994186031903),
    vec3<f32>(0.0482516061458583, 0.101439036467562, 0.811302368396859),
);
const OUTSET: mat3x3<f32> = mat3x3<f32>(
    vec3<f32>(1.19687900512017, -0.0528968517574562, -0.0529716355144438),
    vec3<f32>(-0.0980208811401368, 1.15190312990417, -0.0980434501171241),
    vec3<f32>(-0.0990297440797205, -0.0989611768448433, 1.15107367264116),
);
/// Are the darkest and the brightest light that still differ from others, as powers of 2.
const DARKEST: f32 = -12.47393;
const BRIGHTEST: f32 = 4.026069;
/// Are how much darker and more colorful "Punchy" is.
const PUNCH_POWER: f32 = 1.35;
const PUNCH_COLOR: f32 = 1.4;
/// Is how bright each part of a color looks.
const LUMA: vec3<f32> = vec3<f32>(0.2126, 0.7152, 0.0722);

/// Returns the linear color that a film has after this light.
fn filmed(light: vec3<f32>) -> vec3<f32> {
    let powers = log2(max(INSET * light, vec3<f32>(1e-10)));
    let v = saturate((powers - DARKEST) / (BRIGHTEST - DARKEST));
    // The curve of the film is a polynomial of the sixth degree.
    let curve = v * (-0.20687445 + v * (6.80888933 + v * (-37.60519607
        + v * (93.32681938 + v * (-95.2780858 + v * 33.96372259)))));
    let dark = pow(max(curve, vec3<f32>(0.0)), vec3<f32>(PUNCH_POWER));
    let gray = vec3<f32>(dot(dark, LUMA));
    let punchy = OUTSET * (gray + PUNCH_COLOR * (dark - gray));
    return saturate(pow(max(punchy, vec3<f32>(0.0)), vec3<f32>(2.2)));
}

/// Returns the linear color for light.
///
/// `film` has the exposure, the brightness and the saturation of the map.
/// `own` is how much of its own color the light keeps, and the exposure of that.
fn graded(light: vec3<f32>, film: vec3<f32>, own: vec2<f32>) -> vec3<f32> {
    let color = mix(filmed(light * film.x), saturate(light * own.y), own.x);
    let high = vec3<f32>(max(color.r, max(color.g, color.b)));
    return saturate((high + (color - high) * film.z) * film.y);
}
