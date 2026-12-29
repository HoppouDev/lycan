//! Reads the values that the game gave to the animations of a player.
//!
//! Some of what others do reaches this computer only as a call that starts an animation, and leaves nothing else behind.

use mat::{Memory, Ptr64};

use super::Look;
use crate::error::Result;
use crate::objects::Object;
use crate::types::animation::{AnimationEntry, ShortText};
use crate::types::dictionary::Dictionary;

/// Returns the last value with each of these names, unless the game never set it.
pub(super) fn read<const N: usize>(
    look: &Look,
    model: &Object,
    names: [&str; N],
) -> Result<[Option<i32>; N]> {
    let mut numbers = [None; N];
    for (text, entry) in entries(look, model)? {
        if let Some(place) = names.iter().position(|name| text.is(name)) {
            numbers[place] = Some(entry.integer());
        }
    }
    Ok(numbers)
}

/// Returns every value that a model ever got, with its name.
pub(super) fn entries(look: &Look, model: &Object) -> Result<Vec<(ShortText, AnimationEntry)>> {
    let values: Ptr64<Dictionary> = model.get("_legacyParameters")?;
    // Nobody gave this model a value yet.
    if values.is_null() {
        return Ok(Vec::new());
    }
    let values: Dictionary = look.sbox.read(values)?;
    let entries: Vec<AnimationEntry> = look.items(values.entries, values.count)?;
    let mut batch = look.sbox.batch();
    let texts: Vec<_> = entries.iter().map(|entry| batch.add(entry.name)).collect();
    let read = batch.read()?;
    let texts = texts.into_iter().zip(entries);
    // An entry that is free again has no name.
    let named = texts.filter_map(|(text, entry)| Some((read.get(text).ok()?, entry)));
    Ok(named.collect())
}
