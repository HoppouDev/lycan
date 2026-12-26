//! Builds voxels that show where people spent their time.
//!
//! [`voxels::Voxels`] does that for a recording, and [`Workshop`] in the background.

mod area;
mod jumps;
mod smooth;
mod stays;
mod textures;
mod tree;
mod voxels;
mod workshop;

pub(crate) use self::smooth::FARTHEST;
pub(crate) use self::stays::Choice;
pub(crate) use self::textures::Textures;
pub(crate) use self::voxels::{Voxels, density, level};
pub(crate) use self::workshop::{Built, Detail, News, Order, Source, Workshop};
