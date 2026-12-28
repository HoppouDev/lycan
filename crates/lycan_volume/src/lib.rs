//! Builds voxels that show where people spent their time.
//!
//! [`Voxels`] does that for one map of a recording, and only calculates again what a new [`Choice`]
//! changes.

#![forbid(unsafe_code)]

mod area;
mod jumps;
mod smooth;
mod stays;
mod tree;
mod voxels;

pub use crate::area::Area;
pub use crate::smooth::{BORDERED, FARTHEST};
pub use crate::stays::{Choice, Grid};
pub use crate::tree::{SIDE, Tree, place};
pub use crate::voxels::{Build, CORNERS, SCALE, Voxels, density, level};
