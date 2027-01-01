//! Describes the files of a recording.
//!
//! A recording is a folder in `positions`, named after the unix time at which it started.
//! Its files only ever grow, so one that was cut off is still good up to its last capture:
//!
//! - `recording.bin` has the captures, each with every player at one moment.
//! - `players.txt` has a player's name on each line, and the line's number from 0 is their id.
//! - `maps.txt` has the names of maps in the same way.
//! - `changes.bin` has what else changed or happened, which older recordings lack.
//! - `texts.txt` has the texts that changes refer to, in the way of `players.txt`.
//! - `things.bin` has where animals, shells, swings and parts of fireworks are, which older recordings lack too.
//! - `things.txt` has the names of these things, such as `duck 3f2a91c0`, in the way of `players.txt`.
//!
//! `recording.bin` is a list of slots of 20 bytes, with every number in little-endian order.
//! A capture is a [`Capture`] and then an [`Entry`] for each player.
//! While nobody is in a game there are no captures, which leaves a gap in the times.
//!
//! `changes.bin` has the same slots, with a [`Change`](crate::change::Change) in place of each entry.
//! Its captures have the time and map of one in `recording.bin`, and are missing where nothing changed.
//!
//! `things.bin` is like `recording.bin`, with things in place of players.
//! It has all things at every capture at which one of them moved or turned, and at no less than every fifth.
//! It has none of the captures without a thing, and older recordings only have every fifth.

use bytemuck::{Pod, Zeroable, cast_ref};
use glam::Vec3;

use crate::id::{MapId, PlayerId};
use crate::place::place;
use crate::time::UnixTime;

/// Is the folder with all recordings.
pub const RECORDINGS: &str = "positions";
/// Is the file with the captures.
pub const CAPTURES: &str = "recording.bin";
/// Is the file with the names of maps.
pub const MAPS: &str = "maps.txt";
/// Is the file with the names of players.
pub const NAMES: &str = "players.txt";
/// Is the file with what else changed.
pub const CHANGES: &str = "changes.bin";
/// Is the file with the texts that changes refer to.
pub const TEXTS: &str = "texts.txt";
/// Is the file with where animals, shells, swings and parts of fireworks are.
pub const THINGS: &str = "things.bin";
/// Is the file with the names of all these things.
pub const THING_NAMES: &str = "things.txt";

/// Tells a [`Capture`] from an [`Entry`], which starts with an id that is never negative.
const MARKER: i32 = -1;

/// Starts a capture.
///
/// It is packed because padding before the time would make it longer than an entry.
#[repr(C, packed(4))]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Capture {
    /// Is always [`MARKER`].
    marker: i32,
    /// Is the unix time in milliseconds, right after the players were read.
    unix_ms: u64,
    /// Counts the entries that follow.
    players: u32,
    /// Is the map's line in `maps.txt`.
    map: u32,
}

impl Capture {
    /// Creates the start of a capture with this many players.
    pub(crate) fn new(time: UnixTime, map: MapId, players: u32) -> Self {
        Capture {
            marker: MARKER,
            unix_ms: time.as_millis(),
            players,
            map: map.into(),
        }
    }

    /// Returns the capture that starts in a slot, if one does.
    pub(crate) fn starting(slot: &Entry) -> Option<&Self> {
        let capture: &Capture = cast_ref(slot);
        (capture.marker == MARKER).then_some(capture)
    }

    /// Returns when the players were read.
    #[inline]
    pub fn time(&self) -> UnixTime {
        UnixTime::from_millis(self.unix_ms)
    }

    /// Counts the entries that follow.
    #[inline]
    pub fn players(&self) -> u32 {
        self.players
    }

    /// Returns the map that everyone was on.
    #[inline]
    pub fn map(&self) -> MapId {
        MapId::from({ self.map })
    }
}

/// Holds one player.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct Entry {
    /// Is the player's line in `players.txt`, which is 0 for the player at this computer.
    player: i32,
    /// Is at the player's feet in game units, which are inches.
    x: f32,
    /// Points to the left of `x`.
    y: f32,
    /// Points up.
    z: f32,
    /// Is where the player faces in degrees from -180 to 180, with 0 along +x and 90 along +y.
    r: f32,
}

impl Entry {
    /// Creates the entry of a player at a place in game units, who faces `yaw` degrees.
    pub fn new(player: PlayerId, position: Vec3, yaw: f32) -> Self {
        let [x, y, z] = position.to_array();
        Entry {
            // An id has fewer bits, so it is never negative here.
            player: player.index() as i32,
            x,
            y,
            z,
            r: yaw,
        }
    }

    /// Returns the same entry for another id of the player.
    #[must_use]
    pub fn with_player(self, player: PlayerId) -> Self {
        Entry {
            player: player.index() as i32,
            ..self
        }
    }

    /// Returns whose entry this is, unless a recording was broken or has too many people.
    #[inline]
    pub fn player(&self) -> Option<PlayerId> {
        PlayerId::new(self.player.try_into().ok()?)
    }

    /// Returns where the player's feet are in meters, with y up.
    #[inline]
    pub fn place(&self) -> Vec3 {
        place(Vec3::new(self.x, self.y, self.z))
    }

    /// Returns where the player faces in degrees from -180 to 180, with 0 along +x of the game.
    pub fn yaw(&self) -> f32 {
        self.r
    }
}
