//! Mirrors how Mouse Fishing remembers what others called on this computer.

use std::mem::offset_of;

use mat::Ptr64;
use mat::bytemuck::{Pod, Zeroable};

use super::guid::Guid;
use super::mirror::Mirror;

/// Holds a call in a `Dictionary<(Guid, string), Bucket>`, which has one for each kind and caller.
///
/// The parts of its key and value have no names in the running game, so `Objects` can't read them.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
#[bytemuck(crate = "mat::bytemuck")]
pub(crate) struct CallEntry {
    pub(crate) hash_code: u32,
    pub(crate) next: i32,
    /// References `string`.
    pub(crate) name: Ptr64,
    pub(crate) caller: Guid,
    /// Has how many more calls are allowed and when the last one came, so each call changes it.
    pub(crate) last: [f32; 2],
}

impl Mirror for CallEntry {
    const FIELDS: &[(&str, usize)] = &[
        ("hashCode", offset_of!(Self, hash_code)),
        ("key", offset_of!(Self, name)),
        ("value", offset_of!(Self, last)),
    ];
}
