//! Reads the values that the game gave to the animations of a player.
//!
//! Some of what others do reaches this computer only as a call that starts an animation, and leaves nothing else behind.

use mat::{Memory, Ptr64};

use super::Look;
use crate::error::Result;
use crate::game::entries;
use crate::objects::Object;
use crate::types::animation::{AnimationEntry, ShortText};
use crate::types::dictionary::Dictionary;

/// Returns the last value with each of these names, and 0 for those that the game never set.
pub(super) fn read<const N: usize>(
    look: &Look,
    animation: &Object,
    names: [&str; N],
) -> Result<[i32; N]> {
    let model = look.follow(animation, "PlayerModel")?;
    let values: Ptr64<Dictionary> = model.get("_legacyParameters")?;
    let values: Dictionary = look.sbox.read(values)?;
    let entries: Vec<AnimationEntry> = entries(look.sbox, values.entries, values.count)?;
    let mut batch = look.sbox.batch();
    let texts: Vec<_> = entries.iter().map(|entry| batch.add(entry.name)).collect();
    let read = batch.read()?;
    let mut numbers = [0; N];
    for (text, entry) in texts.into_iter().zip(entries) {
        // An entry that is free again has no name.
        let Ok(text) = read.get::<ShortText>(text) else {
            continue;
        };
        if let Some(place) = names.iter().position(|name| text.is(name)) {
            numbers[place] = entry.number;
        }
    }
    Ok(numbers)
}
