//! Reads what the shader needs that only the bodies of players have.

use super::settings::Settings;
use crate::texture::Content;

/// Is skin with ears, whose colors come from an outfit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Skin<T = usize> {
    /// Says how much of a place is skin in red and ear in green, and how light their color is in blue.
    pub mask: T,
    /// Is how much these colors cover the one of the texture, from 0 to 1.
    pub weight: f32,
    /// Are the darkest and the lightest color of the skin, which the game only makes linear after it mixes them.
    pub skin: [[f32; 3]; 2],
    /// Are the darkest and the lightest color of the ears, in the same form.
    pub ears: [[f32; 3]; 2],
    /// Is how much light from all sides colors the shade, from 0 to 1.
    pub ambience: f32,
    /// Say in red where clothes hide the skin, which is one for the top and one for the bottom.
    pub covers: [Option<T>; 2],
}

impl Skin<String> {
    /// Reads skin without an outfit, or returns nothing if its mask is missing.
    pub(super) fn read(settings: &Settings) -> Option<Self> {
        Some(Skin {
            mask: settings.texture("g_tGradientMask")?,
            weight: settings.float_or("g_flGradientWeight", 1.0),
            skin: [[1.0; 3]; 2],
            ears: [[1.0; 3]; 2],
            ambience: settings.float_or("g_flAmbientWeight", 0.3),
            covers: [None, None],
        })
    }
}

impl<T> Skin<T> {
    /// Replaces all textures, or returns nothing if the mask has no replacement.
    pub(super) fn with<U>(
        &self,
        find: &mut impl FnMut(&T, Content) -> Option<U>,
    ) -> Option<Skin<U>> {
        Some(Skin {
            mask: find(&self.mask, Content::Numbers)?,
            weight: self.weight,
            skin: self.skin,
            ears: self.ears,
            ambience: self.ambience,
            covers: self
                .covers
                .each_ref()
                .map(|cover| find(cover.as_ref()?, Content::Numbers)),
        })
    }
}
