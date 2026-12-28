//! Reads what the shader needs that most things have.

use glam::Vec3;

use super::settings::Settings;
use super::{Bumps, CUTOUT, Material};

/// Returns a material with this shader.
pub(super) fn read(settings: &Settings, material: Material<String>) -> Material<String> {
    // Only this shader converts its color itself.
    let color = settings.color("g_vColorTint").unwrap_or(Vec3::ONE);
    let color = Vec3::from_array(color.to_array().map(linear));
    let has_holes = settings.is_on("F_ALPHA_TEST");
    let opacity = match settings.is_on("F_TRANSLUCENT") {
        true => settings.float_or("g_flOpacityScale", 1.0),
        false => 1.0,
    };
    Material {
        color: color.extend(opacity).to_array(),
        texture: settings.texture("g_tColor"),
        cutout: has_holes.then(|| settings.float_or("g_flAlphaTestReference", CUTOUT)),
        metalness: settings.float_or("g_flMetalness", 0.0),
        bumps: settings.texture("g_tNormal").map(|texture| Bumps {
            texture,
            power: settings.float_or("g_flRoughnessScaleFactor", 1.0),
        }),
        shade: settings.texture("g_tAmbientOcclusion"),
        sun_shade: settings.float_or("g_flAmbientOcclusionDirectDiffuse", 0.0),
        shine_shade: settings.float_or("g_flAmbientOcclusionDirectSpecular", 0.0),
        ..material
    }
}

/// Returns how much light a part of a color stands for, as the standard sRGB says it.
fn linear(value: f32) -> f32 {
    match value <= 0.040_45 {
        true => value / 12.92,
        false => ((value + 0.055) / 1.055).powf(2.4),
    }
}
