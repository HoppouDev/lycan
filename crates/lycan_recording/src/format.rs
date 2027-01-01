//! Describes the files of a recording.
//!
//! A recording is a file such as `1798233756.lycan`, named after the unix time at which it started.
//! Every number in it is in little-endian order, and it has these parts:
//!
//! ```text
//! file   = "lycan", 0, version as u16, then packets
//! packet = mark as [u8; 8]         8b 4c 59 43 4e 0d 0a 1a, to find the next packet after a broken one
//!        | begin, end as u64       unix times of the first and the last capture in milliseconds
//!        | check as u32            CRC-32 of the whole packet with 0 in this place
//!        | sizes as [u32; 4]       bytes of maps, places, changes and things in this packet
//!        | slots as [u32; 3]       slots of places, changes and things in memory
//!        | maps                    names of all maps until now, each with a line feed
//!        | places, changes, things each deflated without any header
//!        | length as u32           bytes of the whole packet, to find the last one from the end
//! list   = first as u32            id of the first name that is new in this packet
//!        | size as u32             bytes of the new names
//!        | names                   each with a line feed
//!        | captures
//! ```
//!
//! A packet has about 30 seconds and needs no other packet, apart from the names in earlier ones.
//! The last half minute has a small packet for each capture, until a single one takes their place.
//! If a recorder is stopped before it has cut them off, some of them are left behind that packet.
//! So a packet does not count if it begins before the one in front of it ends.
//!
//! The captures of changes are slots of 20 bytes, each a [`Capture`] and then its [changes](crate::change::Change).
//! Those of places and things have the numbers of such slots in another order, which packs better:
//!
//! ```text
//! captures = count as u32, times, maps      a number for each capture
//!          | count as u32, people           for each capture 0 if it has those of the last one,
//!                                           or else 1 more than it has, and then their ids
//!          | x, y, z, yaw                   a number for each entry, those with the same id together
//! ```
//!
//! Each list has the differences from number to number, as `u64` or for places as the bits of `f32`.
//! Those of places start again for each id, and have their sign in the lowest bit.
//! All first bytes of a list come first, then all second ones, and so on.
//!
//! Older recordings are a folder in `positions`, named after the unix time at which it started.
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

/// Starts each recording, with the version of the format in the last two bytes.
pub(crate) const START: [u8; 8] = *b"lycan\0\x02\0";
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
