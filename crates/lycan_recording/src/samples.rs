//! Makes up recordings for tests and benchmarks.

use glam::{Vec3, vec3};

use crate::capture::Captures;
use crate::format::Entry;
use crate::id::{MapId, PlayerId};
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

/// Returns captures of up to 20 people who come, go and change their order, with all kinds of numbers.
pub fn wild(count: u64) -> Captures {
    let mut captures = Captures::default();
    for look in 0..count {
        let odd = [f32::NAN, -0.0, f32::INFINITY, f32::MIN_POSITIVE, -1e30];
        let people = (0..20_u16).filter(|person| (look + u64::from(*person)) % 7 != 0);
        let mut entries: Vec<Entry> = people
            .map(|person| {
                let x = odd.get(person as usize).copied();
                let x = x.unwrap_or(f32::from(person) * 100.0 + look as f32 * 0.3);
                let place = Vec3::new(x, look as f32, -700.25);
                Entry::new(PlayerId::from(person), place, look as f32 * -7.7)
            })
            .collect();
        if look % 5 == 0 {
            entries.reverse();
        }
        let time = UnixTime::from_millis(1_798_233_756_123 + look * 50);
        captures.push(time, MapId::from((look / 9) as u32), entries);
    }
    captures
}
