//! Goes along the ways of people from capture to capture.

use std::ops::Range;

use crate::words::METERS;
use bevy::math::{Vec3, vec3};
use lycan_recording::Recording;
use lycan_recording::format::Entry;

/// Is farther than anyone moves between two captures without a teleport or respawn, in meters.
pub(crate) const JUMP: f32 = 200.0 * METERS;
/// Is after how many milliseconds without a capture nobody knows where people went.
pub(crate) const GAP: u64 = 1000;

/// Is the length of a beat in milliseconds, which is short enough for a smooth way.
const BEAT: u64 = 250;

/// Is into how many parts a recording is split, so that no core runs out of work early.
const PARTS: usize = 64;

/// Returns where the feet of a player are in meters, with y up as Bevy expects it.
pub(crate) fn place(entry: &Entry) -> Vec3 {
    vec3(entry.x, entry.z, -entry.y) * METERS
}

/// Returns the beat that a unix time in milliseconds is in.
///
/// The first capture of each beat stands for it, so everything that leaves out captures always
/// picks the same ones.
pub(crate) fn beat(unix_ms: u64) -> u64 {
    unix_ms / BEAT
}

/// Is what a person did between two captures.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Step {
    pub(crate) player: u16,
    pub(crate) from: Vec3,
    pub(crate) to: Vec3,
    /// Is in milliseconds since the first capture of the recording.
    pub(crate) start: u32,
    /// Is in milliseconds.
    pub(crate) length: f32,
}

/// Is a part of a step.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Piece {
    pub(crate) middle: Vec3,
    /// Is in milliseconds since the first capture of the recording.
    pub(crate) start: u32,
    /// Is in milliseconds.
    pub(crate) length: f32,
}

impl Step {
    /// Divides the step into pieces that are at most `size` meters long.
    pub(crate) fn pieces(self, size: f32) -> impl Iterator<Item = Piece> {
        let count = (self.from.distance(self.to) / size).ceil().max(1.0);
        let length = self.length / count;
        (0..count as u32).map(move |index| Piece {
            middle: self.from.lerp(self.to, (index as f32 + 0.5) / count),
            start: self.start + (index as f32 * length) as u32,
            length,
        })
    }
}

/// Splits all captures into parts that threads can work on.
pub(crate) fn parts(recording: &Recording) -> Vec<Range<usize>> {
    let count = recording.len();
    let size = count.div_ceil(PARTS).max(1);
    let starts = (0..count).step_by(size);
    starts.map(|start| start..count.min(start + size)).collect()
}

/// Calls `each` with every step on a map that ends in one of these captures.
pub(crate) fn steps(
    recording: &Recording,
    map: u32,
    captures: Range<usize>,
    mut each: impl FnMut(Step),
) {
    if captures.is_empty() {
        return;
    }
    let begin = recording.begin();
    let mut last = vec![(usize::MAX, Vec3::ZERO); recording.names().len()];
    let (mut last_time, mut was_here) = (0, false);
    // The capture before the first one only tells where people came from.
    for index in captures.start.saturating_sub(1)..captures.end {
        let (capture, entries) = recording.capture(index);
        let (time, is_here) = (capture.unix_ms, capture.map == map);
        let length = time.saturating_sub(last_time);
        let is_step = is_here && was_here && length <= GAP && index >= captures.start;
        let start = last_time.saturating_sub(begin) as u32;
        (last_time, was_here) = (time, is_here);
        for entry in entries {
            // Thousands of names fit, while a recording of hours has a few hundred.
            let Ok(player) = u16::try_from(entry.player) else {
                continue;
            };
            let Some(last) = last.get_mut(usize::from(player)) else {
                continue;
            };
            let to = place(entry);
            let (seen, from) = std::mem::replace(last, (index, to));
            if is_step && seen == index - 1 {
                each(Step {
                    player,
                    from: if from.distance(to) > JUMP { to } else { from },
                    to,
                    start,
                    length: length as f32,
                });
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use bytemuck::cast;
    use lycan_recording::format::{Capture, MARKER};

    use super::*;

    /// Returns a recording of captures, given by their time, map, and players with places in meters.
    pub(crate) fn recording(captures: &[(u64, u32, &[(i32, Vec3)])]) -> Recording {
        let mut slots = Vec::new();
        for &(unix_ms, map, players) in captures {
            slots.push(cast(Capture {
                marker: MARKER,
                unix_ms,
                players: players.len() as u32,
                map,
            }));
            slots.extend(players.iter().map(|&(player, place)| {
                let [x, z, y] = (place / METERS).to_array();
                let (y, r) = (-y, 0.0);
                Entry { player, x, y, z, r }
            }));
        }
        let names = (0..20).map(|id| format!("Player {id}")).collect();
        let maps = vec!["pond".to_owned(), "city".to_owned()];
        Recording::new(slots, names, maps).unwrap()
    }

    fn collect(recording: &Recording, captures: Range<usize>) -> Vec<Step> {
        let mut found = Vec::new();
        steps(recording, 0, captures, |step| found.push(step));
        found
    }

    #[test]
    fn a_step_needs_the_same_person_on_the_same_map_without_a_gap() {
        let (a, b) = (Vec3::ZERO, vec3(1.0, 0.0, 0.0));
        let recording = recording(&[
            (5000, 0, &[(0, a)]),
            (5050, 0, &[(1, a), (0, b)]),
            (5100, 1, &[(0, a), (1, a)]),
            (5150, 0, &[(0, a), (1, a)]),
            (9000, 0, &[(0, b), (1, b)]),
            (9050, 0, &[(1, a)]),
        ]);
        let found = collect(&recording, 0..recording.len());
        let ways: Vec<_> = found
            .iter()
            .map(|s| (s.player, s.start, s.length))
            .collect();
        assert_eq!(ways, [(0, 0, 50.0), (1, 4000, 50.0)]);
        assert!(found[0].from.distance(a) < 1e-4 && found[0].to.distance(b) < 1e-4);
    }

    #[test]
    fn parts_find_the_same_steps_as_the_whole() {
        let places: Vec<_> = (0..200)
            .map(|i| [(0, Vec3::splat(i as f32 * 0.1))])
            .collect();
        let captures: Vec<_> = (0..200)
            .map(|i| (i as u64 * 50, 0, &places[i][..]))
            .collect();
        let recording = recording(&captures);
        let parts = parts(&recording);
        assert!(parts.len() > 1);
        let split: usize = parts
            .into_iter()
            .map(|part| collect(&recording, part).len())
            .sum();
        assert_eq!(split, 199);
        assert_eq!(collect(&recording, 0..200).len(), 199);
    }

    #[test]
    fn a_teleport_is_no_way() {
        let far = Vec3::splat(50.0);
        let recording = recording(&[(0, 0, &[(0, Vec3::ZERO)]), (50, 0, &[(0, far)])]);
        let step = collect(&recording, 0..2)[0];
        assert_eq!(step.from, step.to);
        assert!(step.to.distance(far) < 1e-3);
    }

    #[test]
    fn pieces_are_short_and_keep_the_time() {
        let step = Step {
            player: 0,
            from: Vec3::ZERO,
            to: vec3(1.0, 0.0, 0.0),
            start: 1000,
            length: 50.0,
        };
        let pieces: Vec<Piece> = step.pieces(0.3).collect();
        assert_eq!(pieces.len(), 4);
        assert_eq!(pieces.iter().map(|piece| piece.length).sum::<f32>(), 50.0);
        assert_eq!(pieces[3].middle, vec3(0.875, 0.0, 0.0));
        assert_eq!(pieces[3].start, 1037);
        let still = Step {
            to: Vec3::ZERO,
            ..step
        };
        assert_eq!(still.pieces(0.3).count(), 1);
    }
}
