//! Moves through a recording, and tells where everyone is.

use std::time::Duration;

use bevy::prelude::*;
use lycan_recording::PlayerId;
use lycan_recording::format::Entry;
use lycan_recording::steps::{GAP, JUMP, beat};

use crate::recording::Opened;
use crate::settings::Settings;

/// Is the moment of the recording that is shown.
#[derive(Debug, Default, Resource)]
pub(crate) struct Playback {
    /// Is the time since the first capture, also between two milliseconds so that people move smoothly.
    pub(crate) moment: Duration,
    pub(crate) is_playing: bool,
    /// Is set while the view keeps up with the running game.
    pub(crate) is_live: bool,
    /// Is set while the mouse holds the moment, which must not run away then.
    pub(crate) is_held: bool,
    /// Is the moment before the last jump, to go back to.
    before: Option<Duration>,
}

impl Playback {
    /// Starts at the first moment, or keeps up with the running game.
    pub(crate) fn start(opened: &Opened) -> Self {
        let mut playback = Playback::default();
        if opened.live.is_some() {
            playback.keep_up(opened);
        }
        playback
    }

    /// Shows what happens in the running game now, and from now on.
    pub(crate) fn keep_up(&mut self, opened: &Opened) {
        self.moment = opened.edge();
        (self.is_playing, self.is_live) = (true, true);
    }

    /// Stops at this moment.
    pub(crate) fn pause(&mut self) {
        (self.is_playing, self.is_live) = (false, false);
    }

    /// Goes to a moment.
    pub(crate) fn go_to(&mut self, moment: Duration) {
        self.moment = moment;
        self.is_live = false;
    }

    /// Goes to a moment far away, and remembers this one.
    pub(crate) fn jump(&mut self, moment: Duration) {
        self.before = Some(self.moment);
        self.go_to(moment);
    }

    /// Goes back to before the last jump, or forward again after that.
    pub(crate) fn go_back(&mut self) {
        if let Some(before) = self.before {
            self.jump(before);
        }
    }

    /// Plays or stops, and starts over when it was at the end.
    pub(crate) fn toggle(&mut self, opened: &Opened) {
        if self.is_playing {
            self.pause();
            return;
        }
        self.is_playing = true;
        if opened.live.is_none() && self.moment >= opened.end.since_begin() {
            self.moment = Duration::ZERO;
        }
    }
}

/// Is where someone is at a moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Someone {
    pub(crate) player: PlayerId,
    /// Is at their feet in meters.
    pub(crate) place: Vec3,
    /// Is where they face in radians, turning left from +x.
    pub(crate) yaw: f32,
}

/// Goes on with the recording while it plays.
pub(crate) fn play(
    mut playback: ResMut<Playback>,
    opened: Option<Res<Opened>>,
    settings: Res<Settings>,
    time: Res<Time<Real>>,
) {
    let Some(opened) = opened.filter(|_| playback.is_playing && !playback.is_held) else {
        return;
    };
    if playback.is_live {
        playback.moment = opened.edge();
        return;
    }
    let end = match opened.live {
        // The timeline ends a bit before the edge, and whoever goes to its end wants to keep up.
        Some(_) => opened.edge().min(opened.end.since_begin()),
        None => opened.end.since_begin(),
    };
    playback.moment += time.delta().mul_f64(settings.speed.into());
    if settings.grows {
        // There would be no voxels before the start of their range.
        playback.moment = playback.moment.max(settings.time.start.since_begin());
    }
    if playback.moment >= end {
        playback.moment = end;
        // Playing goes on for as long as the game does.
        playback.is_live = opened.live.is_some();
        playback.is_playing = playback.is_live;
    }
}

/// Returns everyone on the shown map at a moment, between two captures if need be.
pub(crate) fn everyone(opened: &Opened, moment: Duration) -> Vec<Someone> {
    let recording = opened.captures();
    let time = opened.begin + moment;
    let index = recording.find(time);
    let (capture, entries) = recording.capture(index);
    if capture.map() != opened.map || time.since(capture.time()) > GAP {
        return Vec::new();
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
    let someone = |(index, entry): (usize, &Entry)| {
        let next = same(after, index, entry.player()).unwrap_or(entry);
        let player = entry.player()?;
        // Whoever joined a moment ago has no name yet.
        opened
            .knows(player)
            .then(|| between(player, [entry, next], share))
    };
    entries.iter().enumerate().filter_map(someone).collect()
}

/// Returns the entry of a player in a capture, where `index` is their position in another one.
fn same(entries: &[Entry], index: usize, player: Option<PlayerId>) -> Option<&Entry> {
    let is_same = |entry: &&Entry| entry.player() == player;
    // Nearly always, everyone is at the same position in both captures.
    let near = entries.get(index).filter(is_same);
    near.or_else(|| entries.iter().find(is_same))
}

/// Returns someone on their way from one entry to the next.
fn between(player: PlayerId, [from, to]: [&Entry; 2], share: f32) -> Someone {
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
    }
}

/// Returns the way that each of these people took before a moment, starting with where they are.
pub(crate) fn trails(opened: &Opened, moment: Duration, people: &[Someone]) -> Vec<Vec<Vec3>> {
    let recording = opened.captures();
    let time = opened.begin + moment;
    let mut trails: Vec<Vec<Vec3>> = people.iter().map(|someone| vec![someone.place]).collect();
    let mut last = time;
    // A trail ends where someone teleported or was not there.
    let mut is_open = vec![true; people.len()];
    let beat_of = |index: usize| beat(recording.capture(index).0.time());
    for index in (0..=recording.find(time)).rev() {
        let (capture, entries) = recording.capture(index);
        let is_gap = last.since(capture.time()) > GAP;
        if capture.map() != opened.map || is_gap || time.since(capture.time()) > TRAIL {
            break;
        }
        last = capture.time();
        // Counting back from now would pick others each time, and the trail would tremble.
        if index > 0 && beat_of(index - 1) == beat_of(index) {
            continue;
        }
        let ways = people.iter().zip(&mut trails).zip(&mut is_open);
        for (number, ((someone, trail), is_open)) in ways.enumerate() {
            let place = same(entries, number, Some(someone.player)).map(Entry::place);
            let near = place.filter(|place| place.distance(trail[trail.len() - 1]) < TRAIL_JUMP);
            match near {
                Some(place) if *is_open => trail.push(place),
                _ => *is_open = false,
            }
        }
    }
    // The number of places changes with time, also when all of them are the same.
    let is_still = |trail: &[Vec3]| trail.iter().all(|place| *place == trail[0]);
    let trails = trails.iter().map(|trail| match is_still(trail) {
        true => Vec::new(),
        false => curve(trail),
    });
    trails.collect()
}

/// Is how many places at the start of a trail change with each moment.
pub(crate) const FRESH: usize = 1 + BENDS;

/// Rounds the corners of a way.
///
/// It goes from the middle of one part to the middle of the next, with the corner in between
/// pulling it. A new place at the start only changes the way close to it.
fn curve(way: &[Vec3]) -> Vec<Vec3> {
    let (Some(&start), Some(&end)) = (way.first(), way.last()) else {
        return Vec::new();
    };
    let mut curve = vec![start];
    for corner in way.windows(3) {
        let (from, to) = (corner[0].midpoint(corner[1]), corner[1].midpoint(corner[2]));
        curve.extend((0..BENDS).map(|bend| {
            let share = bend as f32 / BENDS as f32;
            let (before, after) = (from.lerp(corner[1], share), corner[1].lerp(to, share));
            before.lerp(after, share)
        }));
    }
    if let [.., before, last] = way {
        curve.push(before.midpoint(*last));
    }
    curve.push(end);
    curve
}

/// Is how long ago the end of a trail is.
const TRAIL: Duration = Duration::from_secs(30);
/// Is farther than anyone moves in a beat without a teleport, in meters, also when they fly.
const TRAIL_JUMP: f32 = 25.0;
/// Is how many straight parts a corner gets, of which more look the same.
const BENDS: usize = 4;

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Arc;

    use lycan_recording::samples::{entry, recording};
    use lycan_recording::{Captures, MapId, Recording, UnixTime};

    use super::*;
    use crate::live::tests::live;

    /// Returns a moment in milliseconds, which can have a part of one.
    fn at(millis: f64) -> Duration {
        Duration::from_secs_f64(millis / 1000.0)
    }

    /// Returns a recording of two people, of whom the first one walks and the second one leaves.
    fn open() -> Opened {
        let walk = |i: u64| (0, vec3(i as f32 * 0.1, 0.0, 0.0));
        let still = (1, vec3(5.0, 0.0, 5.0));
        let players: Vec<_> = (0..100)
            .map(|i| match i {
                0..50 => vec![walk(i), still],
                _ => vec![walk(i)],
            })
            .collect();
        let captures = (0..)
            .zip(&players)
            .map(|(i, players)| (7000 + i * 50, 0, &players[..]));
        let recording = Arc::new(recording(&captures.collect::<Vec<_>>()));
        Opened::new(PathBuf::new(), recording, MapId::default()).unwrap()
    }

    #[test]
    fn going_back_undoes_a_jump_and_the_next_time_repeats_it() {
        let mut playback = Playback::default();
        playback.go_back();
        assert_eq!(playback.moment, Duration::ZERO);
        playback.jump(at(5000.0));
        playback.moment = at(6000.0);
        playback.go_back();
        assert_eq!(playback.moment, Duration::ZERO);
        playback.go_back();
        assert_eq!(playback.moment, at(6000.0));
    }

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
            assert!(
                (people[0].place.x - x).abs() < 1e-3,
                "{} at {moment}",
                people[0].place.x
            );
        }
        assert_eq!(everyone(&opened, at(1000.0)).len(), 2);
        assert_eq!(everyone(&opened, at(3000.0)).len(), 1);
        // Long after the last capture, nobody knows where they are.
        assert!(everyone(&opened, at(9000.0)).is_empty());
    }

    #[test]
    fn a_trail_leads_back_to_where_someone_came_from() {
        let opened = open();
        let people = everyone(&opened, at(2000.0));
        let trails = trails(&opened, at(2000.0), &people);
        assert_eq!(trails[0][0], people[0].place);
        assert!(trails[0].is_sorted_by(|a, b| a.x >= b.x));
        assert!(trails[0].last().unwrap().x < 0.11);
        assert!(
            trails[1]
                .iter()
                .all(|place| place.distance(people[1].place) < 1e-3)
        );
    }

    #[test]
    fn a_trail_stays_in_place_while_time_goes_on() {
        // Someone runs in a zigzag, which has a corner in every capture.
        let places: Vec<_> = (0..200)
            .map(|i| [(0, vec3(i as f32 * 0.3, 0.0, (i % 2) as f32))])
            .collect();
        let captures = (0..).zip(&places);
        let captures: Vec<_> = captures
            .map(|(i, place)| (7000 + i * 50, 0, &place[..]))
            .collect();
        let opened = Opened::new(
            PathBuf::new(),
            Arc::new(recording(&captures)),
            MapId::default(),
        )
        .unwrap();
        let trail = |millis| {
            let moment = at(millis);
            trails(&opened, moment, &everyone(&opened, moment)).remove(0)
        };
        let first = trail(5000.0);
        for step in 1..100 {
            let trail = trail(5000.0 + f64::from(step) * 10.0);
            // The last half second still follows the person.
            let old = first.iter().filter(|place| place.x < 26.0);
            assert!(old.clone().count() > 50);
            for place in old {
                let is_there = trail.iter().any(|other| other.distance(*place) < 1e-3);
                assert!(is_there, "{place} moved after {} ms", step * 10);
            }
        }
    }

    #[test]
    fn a_curve_has_no_sharp_corners_and_keeps_its_ends() {
        let way = [
            Vec3::ZERO,
            Vec3::X,
            vec3(1.0, 0.0, 1.0),
            vec3(2.0, 0.0, 1.0),
        ];
        let curve = curve(&way);
        assert_eq!((curve[0], curve[curve.len() - 1]), (way[0], way[3]));
        for parts in curve.windows(3) {
            let turn = (parts[1] - parts[0]).angle_between(parts[2] - parts[1]);
            assert!(turn.to_degrees() < 35.0, "{} degrees", turn.to_degrees());
        }
        assert_eq!(super::curve(&way[..1]).len(), 2);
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
    fn the_running_game_goes_on_until_the_user_looks_at_another_moment() {
        let mut opened = open();
        assert!(!Playback::start(&opened).is_live);
        opened.live = Some(live(&[]));
        let mut playback = Playback::start(&opened);
        assert!(playback.is_live && playback.is_playing);
        assert_eq!(playback.moment, opened.end.since_begin());
        playback.jump(at(1000.0));
        assert!(!playback.is_live && playback.is_playing);
        playback.keep_up(&opened);
        playback.toggle(&opened);
        assert!(!playback.is_live && !playback.is_playing);
    }
}
