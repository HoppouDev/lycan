//! Reads what the shader needs that draws the wings of insects.

use super::settings::Settings;
use super::{Kind, Material};

/// Are wings that beat too fast to be seen, so that they are there several times (`insect_wings.shader`).
///
/// The red of each corner says which copy it belongs to, from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wings {
    /// Is how often they get from one end to the other in a second.
    pub speed: f32,
    /// Is how much of the way the copies behind them can be seen.
    pub trail: f32,
    /// Is how much they cover of what is behind them, from 0 to 1.
    pub strength: f32,
}

/// Returns a material with this shader.
pub(super) fn read(settings: &Settings, material: Material<String>) -> Material<String> {
    Material {
        color: [1.0; 4],
        texture: settings.texture("g_tBaseColor"),
        roughness: settings.float_or("g_flRoughness", 0.3),
        casts_shadow: false,
        kind: Kind::Wings(Wings {
            speed: settings.float_or("g_flSpeed", 20.0),
            trail: settings.float_or("g_flTrailLength", 0.5),
            strength: settings.float_or("g_flAlphaMultiplier", 1.0),
        }),
        ..material
    }
}
