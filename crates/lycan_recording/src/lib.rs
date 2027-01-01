//! Reads recordings of where players were, and tells how they moved.
//!
//! [`mod@format`] describes the files, and [`Recording`] and [`change::Changes`] load them into memory.
//! [`steps`] goes along the ways of everyone, and [`area`] finds the part of a map that they share.

#![forbid(unsafe_code)]

pub mod area;
mod capture;
pub mod change;
mod columns;
mod error;
pub mod folder;
pub mod format;
pub mod gear;
mod id;
pub mod motion;
mod packet;
mod place;
mod recording;
#[cfg(any(test, feature = "samples"))]
pub mod samples;
pub mod steps;
mod stored;
mod time;
pub mod turn;
mod writer;

pub use crate::capture::Captures;
pub use crate::error::Error;
pub use crate::id::{MapId, PlayerId};
pub use crate::place::{METERS, place};
pub use crate::recording::Recording;
pub use crate::stored::Stored;
pub use crate::time::{Moment, UnixTime};
pub use crate::writer::{Added, Cut, Look, Writer};
