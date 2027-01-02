//! Finds out where everyone is at a moment.

use std::time::Duration;

use bevy::prelude::*;
use lycan_recording::PlayerId;
use lycan_recording::format::Entry;
use lycan_recording::steps::{GAP, JUMP};

use crate::recording::{AllCaptures, Motions, Opened};

/// Is where someone is at a moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Someone {
    pub(crate) player: PlayerId,
    /// Is at their feet in meters.
    pub(crate) place: Vec3,
    /// Is where they face in radians, turning left from +x.
    pub(crate) yaw: f32,
    /// Is how far they are tilted down and to their right in degrees, such as on a swing.
    pub(crate) tilt: Vec2,
}

/// Returns everyone on the shown map at a moment, between two captures if need be.
pub(crate) fn everyone(opened: &Opened, moment: Duration) -> Vec<Someone> {
    everyone_in(opened, &opened.motions(), moment)
}

/// Does the same as [`everyone`] for a caller that has the motions already, which nobody can have twice at once.
pub(crate) fn everyone_in(opened: &Opened, motions: &Motions, moment: Duration) -> Vec<Someone> {
    let now = opened.begin.since_epoch() + moment;
    pairs(opened, moment, |player, entries, share| {
        between(player, entries, share, motions.tilt(player, now))
    })
}

/// Does the same without their tilts, which take longer to find than everything else.
pub(crate) fn everyone_upright(opened: &Opened, moment: Duration) -> Vec<Someone> {
    pairs(opened, moment, |player, entries, share| {
        between(player, entries, share, Vec2::ZERO)
    })
}

/// Returns a player at a moment without their tilt, if they are on the shown map.
pub(crate) fn someone(opened: &Opened, moment: Duration, player: PlayerId) -> Option<Someone> {
    let recording = opened.captures();
    let (entries, after, share) = around(&recording, opened, moment)?;
    let index = entries
        .iter()
        .position(|entry| entry.player() == Some(player))?;
    let next = same(after, index, Some(player)).unwrap_or(&entries[index]);
    let is_known = opened.knows(player);
    is_known.then(|| between(player, [&entries[index], next], share, Vec2::ZERO))
}

/// Returns where a player is at a moment, if they are on the shown map.
pub(crate) fn place(opened: &Opened, moment: Duration, player: PlayerId) -> Option<Vec3> {
    someone(opened, moment, player).map(|someone| someone.place)
}

/// Returns the entries before and after a moment, and how far it is between them, unless nobody was recorded then.
fn around<'a>(
    recording: &'a AllCaptures,
    opened: &Opened,
    moment: Duration,
) -> Option<(&'a [Entry], &'a [Entry], f32)> {
    let time = opened.begin + moment;
    let index = recording.find(time);
    let (capture, entries) = recording.capture(index);
    if capture.map() != opened.map || time.since(capture.time()) > GAP {
        return None;
    }
    let next = (index + 1 < recording.len()).then(|| recording.capture(index + 1));
    let next = next
        .filter(|(next, _)| next.map() == opened.map && next.time().since(capture.time()) <= GAP);
    let share = next.map_or(0.0, |(next, _)| {
        // Whole milliseconds would make people tremble.
        let now = opened.begin.since_epoch() + moment;
        let since = now.saturating_sub(capture.time().since_epoch());
        let step = next.time().since(capture.time());
        since.div_duration_f64(step.max(Duration::from_millis(1))) as f32
    });
    let after = next.map_or(&[][..], |(_, entries)| entries);
    Some((entries, after, share))
}

/// Calls `f` for everyone on the shown map, with their entries before and after a moment, and how far it is between them.
fn pairs<T>(
    opened: &Opened,
    moment: Duration,
    f: impl Fn(PlayerId, [&Entry; 2], f32) -> T,
) -> Vec<T> {
    let recording = opened.captures();
    let Some((entries, after, share)) = around(&recording, opened, moment) else {
        return Vec::new();
    };
    let someone = |(index, entry): (usize, &Entry)| {
        let next = same(after, index, entry.player()).unwrap_or(entry);
        let player = entry.player()?;
        // Whoever joined a moment ago has no name yet.
        opened
            .knows(player)
            .then(|| f(player, [entry, next], share))
    };
    entries.iter().enumerate().filter_map(someone).collect()
}

/// Returns the entry of a player in a capture, where `index` is their position in another one.
pub(super) fn same(entries: &[Entry], index: usize, player: Option<PlayerId>) -> Option<&Entry> {
    let is_same = |entry: &&Entry| entry.player() == player;
    // Nearly always, everyone is at the same position in both captures.
    let near = entries.get(index).filter(is_same);
    near.or_else(|| entries.iter().find(is_same))
}

/// Returns someone on their way from one entry to the next.
fn between(player: PlayerId, [from, to]: [&Entry; 2], share: f32, tilt: Vec2) -> Someone {
    let (start, end) = (from.place(), to.place());
    let (place, yaw) = match start.distance(end) > JUMP {
        true => (start, from.yaw()),
        // The way from 179 to -179 degrees is short.
        false => {
            let turn = (to.yaw() - from.yaw() + 540.0).rem_euclid(360.0) - 180.0;
            // Someone who stands still must not move at all, not even by rounding.
            let place = start.lerp_monotonic(end, share);
            (place, from.yaw() + turn * share)
        }
    };
    Someone {
        player,
        place,
        yaw: yaw.to_radians(),
        tilt,
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Arc;

    use bevy::math::Vec3;
    use lycan_recording::samples::{captures, entry, recording};
    use lycan_recording::{Captures, MapId, Recording, UnixTime};

    use super::*;
    use crate::playback::samples::{at, open};
    use crate::playback::trails;
    use crate::recording::live::DELAY;
    use crate::recording::live::samples::live;
    use crate::recording::{Live, Outfits};

    #[test]
    fn someone_who_stands_still_is_the_same_at_every_moment() {
        // These numbers can't be stored exactly, so mixing them would round differently each time.
        let still = [(0, vec3(12.345, 0.678, -9.101))];
        let captures: Vec<(u64, u32, &[(i32, Vec3)])> =
            (0..400).map(|i| (i * 50, 0, &still[..])).collect();
        let recording = Arc::new(recording(&captures));
        let opened = Opened::new(PathBuf::new(), recording, MapId::default()).unwrap();
        let show = |moment| {
            let people = everyone(&opened, moment);
            (trails(&opened, moment, &people), people)
        };
        let first = show(Duration::ZERO);
        assert_eq!(first.1.len(), 1);
        for step in 1..1000 {
            assert_eq!(show(at(f64::from(step) * 17.3)), first);
        }
    }

    #[test]
    fn people_move_smoothly_between_captures() {
        let opened = open();
        for (moment, x) in [
            (0.0, 0.0),
            (25.0, 0.05),
            (50.0, 0.1),
            (112.5, 0.225),
            (4950.0, 9.9),
        ] {
            let people = everyone(&opened, at(moment));
            let place = place(&opened, at(moment), people[0].player);
            assert_eq!(place, Some(people[0].place));
            assert!(
                (people[0].place.x - x).abs() < 1e-3,
                "{} at {moment}",
                people[0].place.x
            );
        }
        assert_eq!(everyone(&opened, at(1000.0)).len(), 2);
        assert_eq!(everyone(&opened, at(3000.0)).len(), 1);
        assert_eq!(place(&opened, at(3000.0), 1.into()), None);
        // Long after the last capture, nobody knows where they are.
        assert!(everyone(&opened, at(9000.0)).is_empty());
    }

    #[test]
    fn people_move_evenly_while_a_slow_game_runs() {
        let look = |look: u64| (1000 + look * 50, vec3((look / 2) as f32 * 0.1, 0.0, 0.0));
        let (begin, place) = look(0);
        let recording = Arc::new(recording(&[(begin, 0, &[(0, place)])]));
        let game = live(&[]);
        let recent = Arc::clone(&game.recent);
        let map = MapId::default();
        let opened = Opened::follow(recording, map, game, Outfits::default()).unwrap();
        for number in 0..60 {
            let (time, place) = look(number);
            let mut recent = recent.lock().unwrap();
            recent.append(&captures(&[(time, 0, &[(0, place)])]));
            recent.skip_repeats();
            drop(recent);
            // The view is this far behind until the next look.
            for late in (0..50).step_by(10) {
                let moment = Duration::from_millis(number * 50 + late);
                let Some(moment) = moment.checked_sub(DELAY) else {
                    continue;
                };
                let x = everyone(&opened, moment)[0].place.x;
                let expected = moment.as_secs_f32();
                assert!((x - expected).abs() < 1e-3, "{x} at {moment:?}");
            }
        }
    }

    #[test]
    fn a_turn_takes_the_short_way() {
        let mut opened = open();
        let mut captures = Captures::default();
        for (time, yaw) in [(0, 170.0), (100, -170.0)] {
            let entry = entry(PlayerId::YOU, Vec3::ZERO, yaw);
            captures.push(UnixTime::from_millis(time), MapId::default(), [entry]);
        }
        let names = vec!["Player".to_owned()];
        let turning = Recording::new(captures, names, vec!["pond".to_owned()]);
        (opened.recording, opened.begin) = (Arc::new(turning), UnixTime::default());
        let yaw = everyone(&opened, at(50.0))[0].yaw.to_degrees();
        assert!((yaw - 180.0).abs() < 0.1, "{yaw}");
    }

    #[test]
    fn people_are_gone_when_the_game_closed() {
        let still = [(0, Vec3::ZERO)];
        let captures = [(1000, 0, &still[..]), (1250, 0, &still[..])];
        let people = |time| {
            let time = UnixTime::from_millis(time);
            let live = Live { time, ..live(&[]) };
            let summed = Arc::new(recording(&captures));
            let map = MapId::default();
            let opened = Opened::follow(summed, map, live, Outfits::default()).unwrap();
            // The game was played long ago, so this is the last moment.
            everyone(&opened, opened.edge()).len()
        };
        assert_eq!([1250, 4000].map(people), [1, 0]);
    }
}
