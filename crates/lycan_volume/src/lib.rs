//! Builds voxels that show where people spent their time.
//!
//! [`Voxels`] does that for one map of a recording, and only calculates again what a new [`Choice`]
//! changes.

#![forbid(unsafe_code)]

mod area;
mod counts;
mod grid;
mod jumps;
mod smooth;
mod stays;
mod tree;
mod voxels;

pub use crate::area::Area;
pub use crate::grid::Grid;
pub use crate::smooth::{BORDERED, FARTHEST};
pub use crate::stays::Choice;
pub use crate::tree::{Tree, place};
pub use crate::voxels::{Build, CORNERS, SCALE, Voxels, density, level};
