//! Gets colors ready for the screen.

import bevy_core_pipeline::tonemapping::screen_space_dither;
import bevy_render::maths::powsafe;

/// Is about how screens bend colors.
const GAMMA: f32 = 2.2;

/// Returns a color with a fine noise, which hides the steps between the few colors that screens have.
fn dithered(color: vec3<f32>, pixel: vec2<f32>) -> vec3<f32> {
    // The noise is as strong in the dark as in the light, because those steps are too.
    return powsafe(powsafe(color, 1.0 / GAMMA) + screen_space_dither(pixel), GAMMA);
}
