//! Mirrors how s&box counts down.

use mat::bytemuck::{Pod, Zeroable};

/// Counts down to a moment of game time, in seconds.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
#[bytemuck(crate = "mat::bytemuck")]
pub(crate) struct TimeUntil {
    pub(crate) time: f64,
    pub(crate) start_time: f64,
}
