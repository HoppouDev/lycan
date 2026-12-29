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
    /// Has the bits of one to four numbers.
    pub(crate) numbers: [u32; 4],
    /// Says what the numbers are, in its lowest byte.
    kind: u32,
    _rest: u32,
}

impl AnimationEntry {
    /// Returns the value as a number, which is 1 for yes and 0 for no.
    pub(crate) fn number(&self) -> f32 {
        match self.kind.to_le_bytes()[0] {
            // This is `AnimParamType.Float`.
            4 => f32::from_bits(self.numbers[0]),
            _ => self.integer() as f32,
        }
    }

    /// Returns the value as a whole number, as which the game stores yes, no and choices.
    pub(crate) fn integer(&self) -> i32 {
        self.numbers[0].cast_signed()
    }
}

impl Mirror for AnimationEntry {
    const FIELDS: &[(&str, usize)] = &[
        ("key", offset_of!(Self, name)),
        ("hashCode", offset_of!(Self, hash_code)),
        ("value", offset_of!(Self, option)),
    ];
}

/// Holds a signal in a `Dictionary<Key, Pending>`, which is gone after the next frame.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
#[bytemuck(crate = "mat::bytemuck")]
pub(crate) struct SignalEntry {
    pub(crate) hash_code: u32,
    /// Is below -1 for a place that is free again.
    pub(crate) next: i32,
    /// References the `SkinnedModelRenderer` that gets the signal.
    pub(crate) model: Ptr64,
    /// References `string`.
    pub(crate) name: Ptr64,
    reset: Ptr64,
    /// Counts frames, so the same signal in another one is a new one.
    tick: i32,
    _rest: u32,
}

impl Mirror for SignalEntry {
    const FIELDS: &[(&str, usize)] = &[
        ("hashCode", offset_of!(Self, hash_code)),
        ("next", offset_of!(Self, next)),
        ("key", offset_of!(Self, model)),
        ("value", offset_of!(Self, reset)),
    ];
}

/// Is a `string` of up to 26 characters, or the start of a longer one.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
#[bytemuck(crate = "mat::bytemuck")]
pub(crate) struct ShortText {
    pub(crate) class: Ptr64,
    pub(crate) length: i32,
    pub(crate) characters: [u16; 26],
}

impl ShortText {
    /// Returns whether the text is exactly this one.
    pub(crate) fn is(&self, text: &str) -> bool {
        let found = self.found();
        found.is_some_and(|found| text.encode_utf16().eq(found.iter().copied()))
    }

    /// Returns the text, unless it is a longer one.
    pub(crate) fn text(&self) -> Option<String> {
        String::from_utf16(self.found()?).ok()
    }

    fn found(&self) -> Option<&[u16]> {
        self.characters.get(..usize::try_from(self.length).ok()?)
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
