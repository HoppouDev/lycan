//! Mirrors the `Dictionary` of .NET.

use std::mem::offset_of;

use mat::Ptr64;
use mat::bytemuck::{Pod, Zeroable};

use super::hash_set::HashSetEx;
use super::mirror::Mirror;
use super::runtime_type::RuntimeType;

/// Starts a `Dictionary<TKey, TValue>` whose keys and values are references.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
#[bytemuck(crate = "mat::bytemuck")]
pub(crate) struct Dictionary {
    pub(crate) class: Ptr64,
    pub(crate) buckets: Ptr64,
    /// References an array of [`DictionaryEntry`].
    pub(crate) entries: Ptr64,
    pub(crate) comparer: Ptr64,
    pub(crate) keys: Ptr64,
    pub(crate) values: Ptr64,
    pub(crate) fast_mod_multiplier: u64,
    /// Counts the entries that were ever used, also those free again.
    pub(crate) count: i32,
    pub(crate) free_list: i32,
    pub(crate) free_count: i32,
    /// Grows whenever something gets a value.
    pub(crate) version: i32,
}

impl Mirror for Dictionary {
    const FIELDS: &[(&str, usize)] = &[
        ("_entries", offset_of!(Self, entries)),
        ("_count", offset_of!(Self, count)),
        ("_freeList", offset_of!(Self, free_list)),
        ("_version", offset_of!(Self, version)),
    ];
}

/// Holds a key and its value.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
#[bytemuck(crate = "mat::bytemuck")]
pub(crate) struct DictionaryEntry {
    pub(crate) key: Ptr64<RuntimeType>,
    pub(crate) value: Ptr64<HashSetEx>,
    pub(crate) hash_code: u32,
    pub(crate) next: i32,
}
