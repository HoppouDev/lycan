//! Reads recordings of where players were.
//!
//! [`mod@format`] describes the files, [`Recording`] loads one into memory, and [`area`]
//! finds the part of a map that people share.

#![forbid(unsafe_code)]

pub mod area;
pub mod format;
mod recording;

pub use crate::recording::{Recording, folders, is_running, times};
