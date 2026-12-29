//! Has the poses of a body, and mixes them.

use glam::{Quat, Vec3};

/// Has where each bone of the body is, seen from the one that it hangs on.
pub type Pose = Vec<Placed>;

/// Is where a bone is, seen from the one that it hangs on.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Placed {
    /// Is its place in inches.
    pub place: Vec3,
    /// Is how it is turned.
    pub turn: Quat,
}

impl Placed {
    /// Returns what is a share of the way from here to another place.
    pub(super) fn toward(&self, other: &Self, share: f32) -> Self {
        Placed {
            place: self.place.lerp(other.place, share),
            turn: self.turn.slerp(other.turn, share).normalize(),
        }
    }
}
