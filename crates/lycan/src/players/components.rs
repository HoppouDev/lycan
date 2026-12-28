//! Finds the components of a class in a scene.

use mat::{Addr, Map, Memory, Process, Result};

use crate::game::{entries, find};
use crate::types::dictionary::{Dictionary, DictionaryEntry};
use crate::types::hash_set::{HashSet, HashSetEntry, HashSetEx};
use crate::types::runtime_type::RuntimeType;

/// Returns what the index of components in `scene` has for `class`.
pub(super) fn entry_of(
    sbox: &Process,
    map: &Map,
    scene: &str,
    class: Addr,
) -> Result<Option<DictionaryEntry>> {
    let index: Dictionary = sbox.read(find(sbox, map, &format!("[{scene}.objectIndex]"))?)?;
    let entries: Vec<DictionaryEntry> = entries(sbox, index.entries, index.count)?;
    for entry in entries.into_iter().filter(|entry| !entry.key.is_null()) {
        let key: RuntimeType = sbox.read(entry.key)?;
        if Addr::from(key.handle) == class {
            return Ok(Some(entry));
        }
    }
    Ok(None)
}

/// Returns where the live components of `class` are.
pub(super) fn addresses(sbox: &Process, map: &Map, scene: &str, class: Addr) -> Result<Vec<Addr>> {
    let Some(entry) = entry_of(sbox, map, scene, class)? else {
        return Ok(Vec::new());
    };
    let set: HashSetEx = sbox.read(entry.value)?;
    let set: HashSet = sbox.read(set.hash_set)?;
    let entries: Vec<HashSetEntry> = entries(sbox, set.entries, set.count)?;
    Ok(entries
        .into_iter()
        .filter(|entry| !entry.value.is_null())
        .map(|entry| entry.value.into())
        .collect())
}
