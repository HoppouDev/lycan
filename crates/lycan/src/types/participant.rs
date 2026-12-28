//! Mirrors who takes part in an event of Mouse Fishing.

use std::mem::offset_of;

use mat::bytemuck::{Pod, Zeroable};

use super::guid::Guid;
use super::mirror::Mirror;

/// Holds an item of a `List<EventParticipant>`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
#[bytemuck(crate = "mat::bytemuck")]
pub(crate) struct Participant {
    /// Is the connection that controls the player.
    pub(crate) player: Guid,
    pub(crate) score: f32,
}

impl Mirror for Participant {
    const FIELDS: &[(&str, usize)] = &[
        ("PlayerId._a", offset_of!(Self, player)),
        ("Score", offset_of!(Self, score)),
    ];
}
