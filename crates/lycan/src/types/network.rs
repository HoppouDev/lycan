//! Mirrors the objects of s&box that tell who is connected.

use std::mem::offset_of;

use mat::Ptr64;
use mat::bytemuck::{Pod, Zeroable};

use super::mirror::Mirror;
use super::sandbox::{GameObject, Guid};

/// Starts what connects a [`GameObject`] to other computers.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
#[bytemuck(crate = "mat::bytemuck")]
pub(crate) struct NetworkObject {
    pub(crate) class: Ptr64,
    pub(crate) game_object: Ptr64<GameObject>,
    _state: [u64; 13],
    pub(crate) creator: Guid,
    /// Is [`ConnectionInfo::id`] of the player who controls the object.
    pub(crate) owner: Guid,
}

/// Holds a connection in a `Dictionary<Guid, ConnectionInfo>`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
#[bytemuck(crate = "mat::bytemuck")]
pub(crate) struct ConnectionEntry {
    pub(crate) value: Ptr64<ConnectionInfo>,
    pub(crate) hash_code: u32,
    pub(crate) next: i32,
    pub(crate) key: Guid,
}

/// Is someone who is connected, or still connecting.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
#[bytemuck(crate = "mat::bytemuck")]
pub(crate) struct ConnectionInfo {
    pub(crate) class: Ptr64,
    /// References `ConnectionInfoManager`.
    pub(crate) manager: Ptr64,
    /// References `string`.
    pub(crate) name: Ptr64,
    /// References `Dictionary<string, string>`.
    pub(crate) user_data: Ptr64,
    /// Is in milliseconds.
    pub(crate) ping: i32,
    /// Is 5 once the player is done loading.
    pub(crate) state: i32,
    pub(crate) seen_join_attempt: i32,
    pub(crate) join_attempt: u16,
    pub(crate) can_refresh_objects: u8,
    pub(crate) can_spawn_objects: u8,
    pub(crate) can_destroy_objects: u8,
    _pad0: [u8; 3],
    pub(crate) id: Guid,
    _pad1: [u8; 4],
    pub(crate) steam_id: u64,
    pub(crate) offset_minutes: i32,
    _pad2: [u8; 4],
    /// Is a .NET `DateTime` in UTC.
    pub(crate) connection_time: u64,
}

impl Mirror for NetworkObject {
    const FIELDS: &[(&str, usize)] = &[
        ("GameObject", offset_of!(Self, game_object)),
        ("Creator._a", offset_of!(Self, creator)),
        ("Owner._a", offset_of!(Self, owner)),
    ];
}

impl Mirror for ConnectionInfo {
    const FIELDS: &[(&str, usize)] = &[
        ("Name", offset_of!(Self, name)),
        ("Ping", offset_of!(Self, ping)),
        ("State", offset_of!(Self, state)),
        ("ConnectionId._a", offset_of!(Self, id)),
        (
            "ConnectionTime._dateTime._dateData",
            offset_of!(Self, connection_time),
        ),
    ];
}
