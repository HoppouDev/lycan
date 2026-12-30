//! Reads what the shader for fish needs.

use super::settings::Settings;
use crate::texture::Content;

/// Is the skin of a fish, which flops while somebody holds it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fish<T = usize> {
    /// Is how much light from all sides colors the shade, from 0 to 1.
    pub ambience: f32,
    /// Has in red how much each place shines on its own, if any does.
    pub glow: Option<T>,
    /// Is how bright that is.
    pub glow_strength: f32,
    /// Says how it bends, which belongs to the fish and not to its material.
    pub bend: Bend,
}

/// Says how a fish bends, whose tail is in the direction of +y.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bend {
    /// Is the middle from side to side and from the belly to the back, in inches.
    pub middle: [f32; 2],
    /// Is how long the fish is.
    pub length: f32,
    /// Is the direction to which it bends.
    pub toward: [f32; 3],
    /// Is by how many radians it turns for each inch from its middle.
    pub strength: f32,
}

impl Fish<String> {
    pub(super) fn read(settings: &Settings) -> Self {
        let glow_strength = settings.float_or("g_flEmissionStrength", 0.0);
        let glow = settings.texture("g_tEmissionMask");
        Fish {
            ambience: settings.float_or("g_flAmbientWeight", 0.3),
            glow: glow.filter(|_| glow_strength > 0.0),
            glow_strength,
            bend: Bend::default(),
        }
    }
}

impl<T> Fish<T> {
    /// Replaces all textures, and shines nowhere without its mask.
    pub(super) fn with<U>(&self, find: &mut impl FnMut(&T, Content) -> Option<U>) -> Fish<U> {
        Fish {
            ambience: self.ambience,
            glow: self
                .glow
                .as_ref()
                .and_then(|glow| find(glow, Content::Numbers)),
            glow_strength: self.glow_strength,
            bend: self.bend,
        }
    }
}
