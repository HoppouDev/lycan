//! Mirrors the values that a gamemode gave to the animations of a model.

use std::mem::offset_of;

use mat::Ptr64;
use mat::bytemuck::{Pod, Zeroable};

use super::mirror::Mirror;

/// Holds a value in a `Dictionary<string, LegacyParameterValue>`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
#[bytemuck(crate = "mat::bytemuck")]
pub(crate) struct AnimationEntry {
    pub(crate) name: Ptr64<ShortText>,
    pub(crate) hash_code: u32,
    pub(crate) next: i32,
    /// References `string`.
    pub(crate) option: Ptr64,
    /// Is an `int` or a `bool`, while longer values only start here.
    pub(crate) number: i32,
    _rest: [u32; 5],
}

impl Mirror for AnimationEntry {
    const FIELDS: &[(&str, usize)] = &[
        ("key", offset_of!(Self, name)),
        ("hashCode", offset_of!(Self, hash_code)),
        ("value", offset_of!(Self, option)),
    ];
}

/// Is a `string` of up to 18 characters, or the start of a longer one.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
#[bytemuck(crate = "mat::bytemuck")]
pub(crate) struct ShortText {
    pub(crate) class: Ptr64,
    pub(crate) length: i32,
    pub(crate) characters: [u16; 18],
}

impl ShortText {
    /// Returns whether the text is exactly this one.
    pub(crate) fn is(&self, text: &str) -> bool {
        let length = usize::try_from(self.length).unwrap_or_default();
        let characters = self.characters.get(..length);
        characters.is_some_and(|found| text.encode_utf16().eq(found.iter().copied()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_whole_text_is_the_same() {
        let mut text = ShortText::zeroed();
        for (character, into) in "in_water_".encode_utf16().zip(&mut text.characters) {
            *into = character;
        }
        text.length = 8;
        assert!(text.is("in_water") && !text.is("in_wate") && !text.is("in_water_"));
        text.length = -1;
        assert!(!text.is("in_water"));
        text.length = 19;
        assert!(!text.is("in_water"));
    }
}
