//! Reads what the shader for flowers needs, which have another color in each place.

use glam::{Vec4, Vec4Swizzles};

use super::settings::Settings;
use crate::texture::Content;

/// Says how the color of a flower depends on where it stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Varied<T = usize> {
    /// Has all colors from left to right.
    pub colors: T,
    /// Says which color each place has.
    pub noise: T,
    /// Is how often the noise repeats in 1000 inches.
    pub repeats: f32,
    /// Moves the noise in inches.
    pub offset: [f32; 2],
    /// Is how much flowers beside each other differ.
    pub randomness: f32,
}

impl<T> Varied<T> {
    /// Replaces all textures, or returns nothing if one of them has no replacement.
    pub(super) fn with<U>(
        &self,
        find: &mut impl FnMut(&T, Content) -> Option<U>,
    ) -> Option<Varied<U>> {
        Some(Varied {
            colors: find(&self.colors, Content::Colors)?,
            noise: find(&self.noise, Content::Numbers)?,
            repeats: self.repeats,
            offset: self.offset,
            randomness: self.randomness,
        })
    }
}

impl Varied<String> {
    /// Reads the values of a material, or returns nothing if it lacks a texture.
    pub(super) fn read(settings: &Settings) -> Option<Self> {
        let offset = settings.vector("g_vNoiseOffset").unwrap_or(Vec4::ZERO);
        Some(Varied {
            colors: settings.texture("g_tGradientTex")?,
            noise: settings.texture("g_tNoiseTex")?,
            repeats: settings.float_or("g_flNoiseTiling", 1.0),
            offset: offset.xy().to_array(),
            randomness: settings.float_or("g_flNoiseRandomness", 0.0),
        })
    }
}
