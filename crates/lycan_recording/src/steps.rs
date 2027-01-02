//! Goes along the ways of people from capture to capture.

use std::ops::Range;
use std::time::Duration;

use glam::Vec3;

use crate::format::Entry;
use crate::id::{MapId, PlayerId};
use crate::place::METERS;
use crate::recording::Recording;
use crate::time::{Moment, UnixTime};

/// Is farther than anyone moves between two captures without a teleport or respawn, in meters.
pub const JUMP: f32 = 200.0 * METERS;
/// Is after how long without a capture nobody knows where people went.
pub const GAP: Duration = Duration::from_secs(1);

/// Is the longest time between two changes for which the game can have been too slow, instead of somebody who stood still.
///
/// A hidden game only moves on every 100 ms, which is less often than anyone looks at it.
pub const SLOW: Duration = Duration::from_millis(160);

/// Is the length of a beat in milliseconds, which is short enough for a smooth way.
const BEAT: u64 = 250;
/// Is into how many parts a recording is split, so that no core runs out of work early.
const PARTS: usize = 64;

/// Returns the beat that a time is in.
///
/// The first capture of each beat stands for it, so everything that leaves out captures always
/// picks the same ones.
pub fn beat(time: UnixTime) -> u64 {
    time.as_millis() / BEAT
}

/// Is what a person did between two captures.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step {
    /// Is who did it.
    pub player: PlayerId,
    /// Is where they were in meters, with y up.
    pub from: Vec3,
    /// Is where they went.
    pub to: Vec3,
    /// Is when they left.
    pub start: Moment,
    /// Is how long it took them.
    pub length: Duration,
}

/// Is a part of a step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piece {
    /// Is the place in its middle in meters, with y up.
    pub middle: Vec3,
    /// Is when it starts.
    pub start: Moment,
    /// Is how long it takes.
    pub length: Duration,
}

impl Step {
    /// Divides the step into pieces that are at most `size` meters long.
    #[inline]
    pub fn pieces(self, size: f32) -> impl Iterator<Item = Piece> {
        let count = (self.from.distance(self.to) / size).ceil().max(1.0) as u32;
        // Nearly every step is one piece, and dividing millions of time spans takes long.
        let length = match count {
            1 => self.length,
            _ => self.length / count,
        };
        (0..count).map(move |index| Piece {
            middle: (self.from).lerp(self.to, (index as f32 + 0.5) / count as f32),
            start: self.start + length * index,
            length,
        })
    }
}

/// Splits all captures into parts that threads can work on.
pub fn parts(recording: &Recording) -> Vec<Range<usize>> {
    let count = recording.len();
    let size = count.div_ceil(PARTS).max(1);
    let starts = (0..count).step_by(size);
    starts.map(|start| start..count.min(start + size)).collect()
}

/// Calls `each` with every step on a map that ends in one of these captures.
pub fn steps(
    recording: &Recording,
    map: MapId,
    captures: Range<usize>,
    mut each: impl FnMut(Step),
) {
    if captures.is_empty() {
        return;
    }
    let mut last = vec![(usize::MAX, Vec3::ZERO); recording.names().len()];
    let (mut last_time, mut was_here) = (UnixTime::default(), false);
    // The capture before the first one only tells where people came from.
    for index in captures.start.saturating_sub(1)..captures.end {
        let (capture, entries) = recording.capture(index);
        let (time, is_here) = (capture.time(), capture.map() == map);
        let length = time.since(last_time);
        let is_step = is_here && was_here && length <= GAP && index >= captures.start;
        let start = last_time.moment(recording.begin());
        (last_time, was_here) = (time, is_here);
        for (player, to) in entries.iter().filter_map(located) {
            let Some(last) = last.get_mut(player.index()) else {
                continue;
            };
            let (seen, from) = std::mem::replace(last, (index, to));
            if is_step && seen == index - 1 {
                each(Step {
                    player,
                    from: if from.distance(to) > JUMP { to } else { from },
                    to,
                    start,
                    length,
                });
            }
        }
    }
}

/// Returns who is where.
fn located(entry: &Entry) -> Option<(PlayerId, Vec3)> {
    Some((entry.player()?, entry.place()))
}

#[cfg(test)]
mod tests {
    use glam::vec3;

    use super::*;
    use crate::samples::recording;

    fn collect(recording: &Recording, captures: Range<usize>) -> Vec<Step> {
        let mut found = Vec::new();
        steps(recording, MapId::default(), captures, |step| {
            found.push(step)
        });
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
            .map(|s| (s.player.index(), s.start.as_millis(), s.length.as_millis()))
            .collect();
        assert_eq!(ways, [(0, 0, 50), (1, 4000, 50)]);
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
            player: PlayerId::from(0),
            from: Vec3::ZERO,
            to: vec3(1.0, 0.0, 0.0),
            start: Moment::from_millis(1000),
            length: Duration::from_millis(50),
        };
        let pieces: Vec<Piece> = step.pieces(0.3).collect();
        assert_eq!(pieces.len(), 4);
        assert_eq!(
            pieces.iter().map(|piece| piece.length).sum::<Duration>(),
            step.length
        );
        assert_eq!(pieces[3].middle, vec3(0.875, 0.0, 0.0));
        assert_eq!(pieces[3].start, Moment::from_millis(1037));
        let still = Step {
            to: Vec3::ZERO,
            ..step
        };
        assert_eq!(still.pieces(0.3).count(), 1);
    }
}
