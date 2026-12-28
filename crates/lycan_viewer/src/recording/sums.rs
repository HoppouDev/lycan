//! Sums up how many people were on a map, and for how long.

use std::cmp::Reverse;
use std::time::Duration;

use lycan_recording::steps::{GAP, parts, steps};
use lycan_recording::{MapId, Moment, PlayerId, Recording, UnixTime};
use rayon::prelude::*;

/// Is how many values the graph of people online has.
pub(crate) const GRAPH: usize = 160;

/// Returns the map with the most captures.
pub(crate) fn main_map(recording: &Recording) -> MapId {
    let mut captures = vec![0; recording.maps().len()];
    for index in 0..recording.len() {
        if let Some(count) = captures.get_mut(recording.capture(index).0.map().index()) {
            *count += 1;
        }
    }
    let most = (0..).zip(captures).max_by_key(|(_, count)| *count);
    most.and_then(|(map, _)| MapId::new(map))
        .unwrap_or_default()
}

/// Returns everyone who was on a map with their time, the longest first.
pub(super) fn present(recording: &Recording, map: MapId) -> Vec<(PlayerId, Duration)> {
    let count = recording.names().len();
    let times = parts(recording).into_par_iter().map(|part| {
        let mut times = vec![Duration::ZERO; count];
        steps(recording, map, part, |step| {
            times[step.player.index()] += step.length;
        });
        times
    });
    let add = |mut all: Vec<Duration>, times: Vec<Duration>| {
        all.iter_mut()
            .zip(times)
            .for_each(|(all, time)| *all += time);
        all
    };
    let times = times.reduce(|| vec![Duration::ZERO; count], add);
    let mut present: Vec<_> = recording.players().zip(times).collect();
    present.retain(|(_, time)| !time.is_zero());
    present.sort_by_key(|(_, time)| Reverse(*time));
    present
}

/// Returns how many people were on a map at a time, and nobody in a gap.
pub(crate) fn count(recording: &Recording, map: MapId, time: UnixTime) -> u32 {
    let (capture, _) = recording.capture(recording.find(time));
    let is_near = capture.map() == map && time.since(capture.time()) <= GAP;
    if is_near { capture.players() } else { 0 }
}

/// Returns how many people were on a map in the middle of each part of the time.
pub(super) fn online(recording: &Recording, map: MapId, end: Moment) -> Vec<f32> {
    let halves = 2 * GRAPH as u32;
    let middles = (0..GRAPH as u32).map(|part| end.since_begin() * (2 * part + 1) / halves);
    middles
        .map(|middle| count(recording, map, recording.begin() + middle) as f32)
        .collect()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Arc;

    use bevy::math::Vec3;
    use lycan_recording::samples::recording;

    use super::*;
    use crate::recording::Opened;

    #[test]
    fn the_main_map_has_the_most_captures_and_others_leave_a_gap() {
        let (one, two) = ([(3, Vec3::ZERO)], [(3, Vec3::ZERO), (4, Vec3::ONE)]);
        let captures: Vec<_> = (0..300)
            .map(|i| match i {
                0..100 => (i * 100, 0, &one[..]),
                _ => (i * 100, 1, &two[..]),
            })
            .collect();
        let recording = Arc::new(recording(&captures));
        let opened = Opened::new(PathBuf::new(), recording, 1.into()).unwrap();
        assert_eq!(main_map(&opened.recording), 1.into());
        assert_eq!(opened.begin, UnixTime::default());
        assert_eq!(opened.end, Moment::from_millis(29_900));
        assert_eq!((opened.online[10], opened.online[GRAPH - 1]), (0.0, 2.0));
        let counts = [5_000, 10_000, 30_900, 31_000];
        let counts = counts.map(UnixTime::from_millis);
        let counts = counts.map(|time| count(&opened.recording, 1.into(), time));
        assert_eq!(counts, [0, 2, 2, 0]);
        let times = opened.present.iter().map(|(_, time)| time.as_millis());
        assert_eq!(times.collect::<Vec<_>>(), [19_900, 19_900]);
        assert_eq!(opened.name(3.into()), "Player 3");
        assert_eq!(opened.name(999.into()), "(no visible name)");
    }
}
