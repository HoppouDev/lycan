//! Mirrors what connects an object to other computers.

use std::mem::offset_of;

use mat::Ptr64;
use mat::bytemuck::{Pod, Zeroable};

use super::game_object::GameObject;
use super::guid::Guid;
use super::mirror::Mirror;

/// Starts what connects a [`GameObject`] to other computers.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
#[bytemuck(crate = "mat::bytemuck")]
pub(crate) struct NetworkObject {
    pub(crate) class: Ptr64,
    pub(crate) game_object: Ptr64<GameObject>,
    _state: [u64; 13],
    pub(crate) creator: Guid,
    /// Is [`ConnectionInfo::id`](super::connection_info::ConnectionInfo::id) of the player who controls the object.
    pub(crate) owner: Guid,
}

impl Mirror for NetworkObject {
    const FIELDS: &[(&str, usize)] = &[
        ("GameObject", offset_of!(Self, game_object)),
        ("Creator._a", offset_of!(Self, creator)),
        ("Owner._a", offset_of!(Self, owner)),
    ];
}
