//! Reads what the shader needs that bends what is behind it.

use glam::Vec3;

use super::settings::Settings;
use super::{Bumps, Kind, Material};

/// Bends what is behind it, and blurs it where it is rough (`glass.shader`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glass {
    /// Is how much of its color it has itself where it is rough, instead of letting light through.
    pub absorption: f32,
    /// Is how much it blurs what is behind it.
    pub blur: f32,
    /// Is how much slower light is in it than in air.
    pub refraction: f32,
}

/// Returns a material with this shader.
pub(super) fn read(settings: &Settings, material: Material<String>) -> Material<String> {
    let color = settings.color("g_flTintColor").unwrap_or(Vec3::ONE);
    let roughness = settings.color("TextureRoughness").map(|color| color.x);
    Material {
        color: color.extend(1.0).to_array(),
        texture: settings.texture("g_tColor"),
        roughness: roughness.unwrap_or(material.roughness),
        bumps: settings.texture("g_tNormal").map(|texture| Bumps {
            texture,
            power: 1.0,
        }),
        kind: Kind::Glass(Glass {
            absorption: settings.float_or("AlbedoAbsorption", 0.0),
            blur: settings.float_or("g_flBlurAmount", 0.0),
            // Nothing is thinner than air, and the shader divides by this.
            refraction: settings.float_or("g_flRefractionStrength", 1.005).max(1.0),
        }),
        ..material
    }
}
