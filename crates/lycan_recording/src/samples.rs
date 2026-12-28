//! Makes up recordings for tests and benchmarks.

use glam::{Vec3, vec3};

use crate::capture::Captures;
use crate::format::Entry;
use crate::id::PlayerId;
use crate::place::METERS;
use crate::recording::Recording;
use crate::time::UnixTime;

/// Is how many players a made up recording has names for.
const PLAYERS: usize = 100;

/// Is a capture with its unix time in milliseconds, the number of its map, and its players.
///
/// Each player has a number and a place in meters, with y up.
pub type Sample<'a> = (u64, u32, &'a [(i32, Vec3)]);

/// Returns a player at a place in meters with y up, who faces `yaw` degrees.
pub fn entry(player: PlayerId, place: Vec3, yaw: f32) -> Entry {
    let position = place / METERS;
    Entry::new(player, vec3(position.x, -position.z, position.y), yaw)
}

/// Returns these captures.
///
/// # Panics
///
/// Panics when a player has a number that is no id.
pub fn captures(samples: &[Sample<'_>]) -> Captures {
    let mut captures = Captures::default();
    for &(time, map, players) in samples {
        let entries = players.iter().map(|&(number, place)| {
            let player: u16 = number.try_into().expect("a sample should have small ids");
            entry(player.into(), place, 0.0)
        });
        captures.push(UnixTime::from_millis(time), map.into(), entries);
    }
    captures
}

/// Returns a recording of captures on the maps `pond` and `city`.
///
/// # Panics
///
/// Panics when a player has a number that is no id.
pub fn recording(samples: &[Sample<'_>]) -> Recording {
    let names = (0..PLAYERS).map(|id| format!("Player {id}")).collect();
    let maps = vec!["pond".to_owned(), "city".to_owned()];
    Recording::new(captures(samples), names, maps)
}
