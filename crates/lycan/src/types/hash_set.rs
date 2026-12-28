//! Mirrors the `HashSet` of .NET, and what s&box puts around it.

use std::mem::offset_of;

use mat::Ptr64;
use mat::bytemuck::{Pod, Zeroable};

use super::mirror::Mirror;

/// Starts s&box's wrapper around a `HashSet<T>`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
#[bytemuck(crate = "mat::bytemuck")]
pub(crate) struct HashSetEx {
    pub(crate) class: Ptr64,
    pub(crate) hash_set: Ptr64<HashSet>,
}

impl Mirror for HashSetEx {
    const FIELDS: &[(&str, usize)] = &[("_hashset", offset_of!(Self, hash_set))];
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

impl Mirror for HashSet {
    const FIELDS: &[(&str, usize)] = &[
        ("_entries", offset_of!(Self, entries)),
        ("_count", offset_of!(Self, count)),
        ("_freeList", offset_of!(Self, free_list)),
    ];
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
