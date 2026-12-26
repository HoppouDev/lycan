//! Mirrors the collections of .NET and s&box that list components.

use std::mem::offset_of;

use mat::Ptr64;
use mat::bytemuck::{Pod, Zeroable};

use super::mirror::Mirror;

/// Is where the items of a .NET array start, behind its class and length.
pub(crate) const ARRAY_ITEMS: u64 = 0x10;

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

/// Is the `Type` of a class.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
#[bytemuck(crate = "mat::bytemuck")]
pub(crate) struct RuntimeType {
    pub(crate) class: Ptr64,
    pub(crate) keepalive: Ptr64,
    pub(crate) cache: u64,
    /// Points to what every object of the class starts with.
    pub(crate) handle: Ptr64,
}

/// Starts s&box's wrapper around a `HashSet<T>`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
#[bytemuck(crate = "mat::bytemuck")]
pub(crate) struct HashSetEx {
    pub(crate) class: Ptr64,
    pub(crate) hash_set: Ptr64<HashSet>,
}

/// Starts a `HashSet<T>` of references.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
#[bytemuck(crate = "mat::bytemuck")]
pub(crate) struct HashSet {
    pub(crate) class: Ptr64,
    pub(crate) buckets: Ptr64,
    /// References an array of [`HashSetEntry`].
    pub(crate) entries: Ptr64,
    pub(crate) comparer: Ptr64,
    pub(crate) fast_mod_multiplier: u64,
    /// Counts the entries that were ever used, also those free again.
    pub(crate) count: i32,
    pub(crate) free_list: i32,
}

/// Holds an item, or null once it was removed.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
#[bytemuck(crate = "mat::bytemuck")]
pub(crate) struct HashSetEntry {
    pub(crate) value: Ptr64,
    pub(crate) hash_code: i32,
    pub(crate) next: i32,
}

impl Mirror for Dictionary {
    const FIELDS: &[(&str, usize)] = &[
        ("_entries", offset_of!(Self, entries)),
        ("_count", offset_of!(Self, count)),
        ("_freeList", offset_of!(Self, free_list)),
    ];
}

impl Mirror for RuntimeType {
    const FIELDS: &[(&str, usize)] = &[("m_handle", offset_of!(Self, handle))];
}

impl Mirror for HashSetEx {
    const FIELDS: &[(&str, usize)] = &[("_hashset", offset_of!(Self, hash_set))];
}

impl Mirror for HashSet {
    const FIELDS: &[(&str, usize)] = &[
        ("_entries", offset_of!(Self, entries)),
        ("_count", offset_of!(Self, count)),
        ("_freeList", offset_of!(Self, free_list)),
    ];
}
