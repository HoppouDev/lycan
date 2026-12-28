//! Reads what the shader for the fuzz on moss needs.

use super::settings::Settings;
use crate::texture::Content;

/// Says how the fuzz on moss looks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fuzz<T = usize> {
    /// Is how long the strands are.
    pub heights: T,
    /// Is how often both textures repeat.
    pub repeats: f32,
    /// Is how many strands there are on each side of the texture.
    pub density: f32,
    /// Is how wide each strand is.
    pub thickness: f32,
    /// Is how much thinner strands get to the outside.
    pub taper: f32,
    /// Is the shortest strand that is there at all.
    pub shortest: f32,
    /// Is how many strands end before the outside.
    pub ends: f32,
}

impl<T> Fuzz<T> {
    /// Replaces all textures, or returns nothing if one of them has no replacement.
    pub(super) fn with<U>(
        &self,
        find: &mut impl FnMut(&T, Content) -> Option<U>,
    ) -> Option<Fuzz<U>> {
        Some(Fuzz {
            heights: find(&self.heights, Content::Numbers)?,
            repeats: self.repeats,
            density: self.density,
            thickness: self.thickness,
            taper: self.taper,
            shortest: self.shortest,
            ends: self.ends,
        })
    }
}

impl Fuzz<String> {
    /// Reads the values of a material, or returns nothing if it lacks what fuzz is made of.
    pub(super) fn read(settings: &Settings) -> Option<Self> {
        Some(Fuzz {
            heights: settings.texture("g_tHeightMask")?,
            repeats: settings.float_or("g_flTexTiling", 1.0),
            density: settings.float("g_flDensity")?,
            thickness: settings.float_or("g_flThickness", 1.0),
            taper: settings.float_or("g_flLengthTaper", 0.0),
            shortest: settings.float_or("g_flClipThreshold", 0.0),
            ends: settings.float_or("g_flLengthClip", 1.0),
        })
    }
}
