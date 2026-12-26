//! Describes the files of a recording.
//!
//! A recording is a folder in `positions`, named after the unix time at which it started.
//! Its files only ever grow, so one that was cut off is still good up to its last capture:
//!
//! - `recording.bin` has the captures, each with every player at one moment.
//! - `players.txt` has a player's name on each line, and the line's number from 0 is their id.
//! - `maps.txt` has the names of maps in the same way.
//!
//! `recording.bin` is a list of slots of 20 bytes, with every number in little-endian order.
//! A capture is a [`Capture`] and then an [`Entry`] for each player.
//! While nobody is in a game there are no captures, which leaves a gap in the times.

use bytemuck::{Pod, Zeroable};

/// Is the folder with all recordings.
pub const RECORDINGS: &str = "positions";
/// Is the file with the captures.
pub const CAPTURES: &str = "recording.bin";
/// Is the file with the names of maps.
pub const MAPS: &str = "maps.txt";
/// Is the file with the names of players.
pub const NAMES: &str = "players.txt";

/// Tells a [`Capture`] from an [`Entry`], which starts with an id that is never negative.
pub const MARKER: i32 = -1;

/// Starts a capture.
// It is packed because padding before the time would make it longer than an entry.
#[repr(C, packed(4))]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Capture {
    /// Is always [`MARKER`].
    pub marker: i32,
    /// Is the unix time in milliseconds, right after the players were read.
    pub unix_ms: u64,
    /// Counts the entries that follow.
    pub players: u32,
    /// Is the map's line in `maps.txt`.
    pub map: u32,
}

/// Holds one player.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Entry {
    /// Is the player's line in `players.txt`, which is 0 for the player at this computer.
    pub player: i32,
    /// Is at the player's feet in game units, which are inches.
    pub x: f32,
    /// Points to the left of `x`.
    pub y: f32,
    /// Points up.
    pub z: f32,
    /// Is where the player faces in degrees from -180 to 180, with 0 along +x and 90 along +y.
    pub r: f32,
}
