//! Finds the components of a scene by their class.

use mat::{Addr, Map, Memory, Process, Result};

use crate::game::{entries, find};
use crate::types::dictionary::{Dictionary, DictionaryEntry};
use crate::types::hash_set::{HashSet, HashSetEntry, HashSetEx};
use crate::types::runtime_type::RuntimeType;

/// Has what the index of a scene knew about each class at one moment.
#[derive(Debug, Default)]
pub(crate) struct Index {
    /// Has each class by what its objects start with.
    classes: Vec<(Addr, DictionaryEntry)>,
}

impl Index {
    /// Reads the index of the scene that `scene` leads to.
    pub(super) fn read(sbox: &Process, map: &Map, scene: &str) -> Result<Self> {
        let index: Dictionary = sbox.read(find(sbox, map, &format!("[{scene}.objectIndex]"))?)?;
        let mut entries: Vec<DictionaryEntry> = entries(sbox, index.entries, index.count)?;
        entries.retain(|entry| !entry.key.is_null());
        // A scene has hundreds of classes, and a batch takes only a few system calls for them.
        let mut batch = sbox.batch();
        let keys: Vec<_> = entries.iter().map(|entry| batch.add(entry.key)).collect();
        let keys = keys.into_iter().zip(entries);
        let read = batch.read()?;
        // A type can only be out of reach when the game replaced the index meanwhile.
        let class = |(key, entry)| Some((read.get::<RuntimeType>(key).ok()?.handle.into(), entry));
        Ok(Index {
            classes: keys.filter_map(class).collect(),
        })
    }

    /// Returns what the index has for `class`.
    pub(super) fn entry(&self, class: Addr) -> Option<DictionaryEntry> {
        let mut classes = self.classes.iter();
        classes
            .find(|(known, _)| *known == class)
            .map(|(_, entry)| *entry)
    }

    /// Returns where the live components of `class` are.
    pub(crate) fn all(&self, sbox: &Process, class: Addr) -> Result<Vec<Addr>> {
        let Some(entry) = self.entry(class) else {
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
}
