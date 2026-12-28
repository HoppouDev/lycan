//! Moves through a recording, and tells where everyone is.

use bevy::prelude::*;
use lycan_recording::format::Entry;

use crate::recording::Opened;
use crate::settings::Settings;
use crate::steps::{GAP, JUMP, beat, place};

/// Is the moment of the recording that is shown.
#[derive(Debug, Default, Resource)]
pub(crate) struct Playback {
    /// Is in milliseconds since the first capture.
    pub(crate) moment: f64,
    pub(crate) is_playing: bool,
    /// Is set while the view keeps up with the running game.
    pub(crate) is_live: bool,
    /// Is set while the mouse holds the moment, which must not run away then.
    pub(crate) is_held: bool,
    /// Is the moment before the last jump, to go back to.
    before: Option<f64>,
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
    pub(crate) fn go_to(&mut self, moment: f64) {
        self.moment = moment;
        self.is_live = false;
    }

    /// Goes to a moment far away, and remembers this one.
    pub(crate) fn jump(&mut self, moment: f64) {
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
        if opened.live.is_none() && self.moment >= f64::from(opened.length) {
            self.moment = 0.0;
        }
    }
}

/// Is where someone is at a moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Someone {
    pub(crate) player: u16,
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
        Some(_) => opened.edge().min(opened.length.into()),
        None => opened.length.into(),
    };
    playback.moment += time.delta_secs_f64() * 1000.0 * f64::from(settings.speed);
    if settings.grows {
        // There would be no voxels before the start of their range.
        playback.moment = playback.moment.max(settings.time.start.into());
    }
    if playback.moment >= end {
        playback.moment = end;
        // Playing goes on for as long as the game does.
        playback.is_live = opened.live.is_some();
        playback.is_playing = playback.is_live;
    }
}

/// Returns everyone on the shown map at a moment, between two captures if need be.
pub(crate) fn everyone(opened: &Opened, moment: f64) -> Vec<Someone> {
    let recording = opened.captures();
    let time = opened.begin + moment as u64;
    let index = recording.find(time);
    let (capture, entries) = recording.capture(index);
    if capture.map != opened.map || time.saturating_sub(capture.unix_ms) > GAP {
        return Vec::new();
    }
    let next = (index + 1 < recording.len()).then(|| recording.capture(index + 1));
    let next =
        next.filter(|(next, _)| next.map == opened.map && next.unix_ms - capture.unix_ms <= GAP);
    let share = next.map_or(0.0, |(next, _)| {
        let since = opened.begin as f64 + moment - capture.unix_ms as f64;
        since / (next.unix_ms - capture.unix_ms).max(1) as f64
    });
    let after = next.map_or(&[][..], |(_, entries)| entries);
    let someone = |(index, entry): (usize, &Entry)| {
        let is_same = |other: &&Entry| other.player == entry.player;
        // Nearly always, everyone is at the same position in both captures.
        let same = after.get(index).filter(is_same);
        let next = same.or_else(|| after.iter().find(is_same)).unwrap_or(entry);
        let (from, to) = (place(entry), place(next));
        let (place, yaw) = match from.distance(to) > JUMP {
            true => (from, entry.r),
            // The way from 179 to -179 degrees is short.
            false => {
                let turn = (next.r - entry.r + 540.0).rem_euclid(360.0) - 180.0;
                // Someone who stands still must not move at all, not even by rounding.
                let place = from.lerp_monotonic(to, share as f32);
                (place, entry.r + turn * share as f32)
            }
        };
        let player = u16::try_from(entry.player).ok()?;
        // Whoever joined a moment ago has no name yet.
        opened.knows(player).then_some(Someone {
            player,
            place,
            yaw: yaw.to_radians(),
        })
    };
    entries.iter().enumerate().filter_map(someone).collect()
}

/// Returns the way that each of these people took before a moment, starting with where they are.
pub(crate) fn trails(opened: &Opened, moment: f64, people: &[Someone]) -> Vec<Vec<Vec3>> {
    let recording = opened.captures();
    let time = opened.begin + moment as u64;
    let mut trails: Vec<Vec<Vec3>> = people.iter().map(|someone| vec![someone.place]).collect();
    let mut last = time;
    // A trail ends where someone teleported or was not there.
    let mut is_open = vec![true; people.len()];
    for index in (0..=recording.find(time)).rev() {
        let (capture, entries) = recording.capture(index);
        let is_gap = last.saturating_sub(capture.unix_ms) > GAP;
        if capture.map != opened.map || is_gap || time.saturating_sub(capture.unix_ms) > TRAIL {
            break;
        }
        last = capture.unix_ms;
        // Counting back from now would pick others each time, and the trail would tremble.
        let before = index.checked_sub(1).map(|index| recording.capture(index).0);
        if before.is_some_and(|before| beat(before.unix_ms) == beat(capture.unix_ms)) {
            continue;
        }
        let ways = people.iter().zip(&mut trails).zip(&mut is_open);
        for (number, ((someone, trail), is_open)) in ways.enumerate() {
            let is_same = |entry: &&Entry| entry.player == i32::from(someone.player);
            // Nearly always, everyone is at the same position in all captures.
            let same = entries.get(number).filter(is_same);
            let place = same.or_else(|| entries.iter().find(is_same)).map(place);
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

/// Is the length of a trail in milliseconds.
const TRAIL: u64 = 30_000;
/// Is farther than anyone moves in a beat without a teleport, in meters, also when they fly.
const TRAIL_JUMP: f32 = 25.0;
/// Is how many straight parts a corner gets, of which more look the same.
const BENDS: usize = 4;

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Arc;

    use super::*;
    use crate::live::tests::live;
    use crate::steps::tests::recording;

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
        Opened::new(PathBuf::new(), recording, 0, None).unwrap()
    }

    #[test]
    fn going_back_undoes_a_jump_and_the_next_time_repeats_it() {
        let mut playback = Playback::default();
        playback.go_back();
        assert_eq!(playback.moment, 0.0);
        playback.jump(5000.0);
        playback.moment = 6000.0;
        playback.go_back();
        assert_eq!(playback.moment, 0.0);
        playback.go_back();
        assert_eq!(playback.moment, 6000.0);
    }

    #[test]
    fn someone_who_stands_still_is_the_same_at_every_moment() {
        // These numbers can't be stored exactly, so mixing them would round differently each time.
        let still = [(0, vec3(12.345, 0.678, -9.101))];
        let captures: Vec<(u64, u32, &[(i32, Vec3)])> =
            (0..400).map(|i| (i * 50, 0, &still[..])).collect();
        let recording = Arc::new(recording(&captures));
        let opened = Opened::new(PathBuf::new(), recording, 0, None).unwrap();
        let at = |moment| {
            let people = everyone(&opened, moment);
            (trails(&opened, moment, &people), people)
        };
        let first = at(0.0);
        assert_eq!(first.1.len(), 1);
        for step in 1..1000 {
            assert_eq!(at(f64::from(step) * 17.3), first);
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
            let people = everyone(&opened, moment);
            assert!(
                (people[0].place.x - x).abs() < 1e-3,
                "{} at {moment}",
                people[0].place.x
            );
        }
        assert_eq!(everyone(&opened, 1000.0).len(), 2);
        assert_eq!(everyone(&opened, 3000.0).len(), 1);
        // Long after the last capture, nobody knows where they are.
        assert!(everyone(&opened, 9000.0).is_empty());
    }

    #[test]
    fn a_trail_leads_back_to_where_someone_came_from() {
        let opened = open();
        let people = everyone(&opened, 2000.0);
        let trails = trails(&opened, 2000.0, &people);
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
        let opened = Opened::new(PathBuf::new(), Arc::new(recording(&captures)), 0, None).unwrap();
        let trail = |moment: f64| trails(&opened, moment, &everyone(&opened, moment)).remove(0);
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
        let recording = recording(&[(0, 0, &[(0, Vec3::ZERO)]), (100, 0, &[(0, Vec3::ZERO)])]);
        let (_, before) = recording.capture(0);
        let (_, after) = recording.capture(1);
        let turned = |entry: &Entry, r| Entry { r, ..*entry };
        let slots = [
            (0_u64, turned(&before[0], 170.0)),
            (100, turned(&after[0], -170.0)),
        ];
        let slots = slots.into_iter().flat_map(|(unix_ms, entry)| {
            let capture = lycan_recording::format::Capture {
                marker: -1,
                unix_ms,
                players: 1,
                map: 0,
            };
            [bytemuck::cast(capture), entry]
        });
        let names = vec!["Player".to_owned()];
        let turning =
            lycan_recording::Recording::new(slots.collect(), names, vec!["pond".to_owned()]);
        (opened.recording, opened.begin) = (Arc::new(turning.unwrap()), 0);
        let yaw = everyone(&opened, 50.0)[0].yaw.to_degrees();
        assert!((yaw - 180.0).abs() < 0.1, "{yaw}");
    }

    #[test]
    fn the_running_game_goes_on_until_the_user_looks_at_another_moment() {
        let mut opened = open();
        assert!(!Playback::start(&opened).is_live);
        opened.live = Some(live(&[]));
        let mut playback = Playback::start(&opened);
        assert!(playback.is_live && playback.is_playing);
        assert_eq!(playback.moment, f64::from(opened.length));
        playback.jump(1000.0);
        assert!(!playback.is_live && playback.is_playing);
        playback.keep_up(&opened);
        playback.toggle(&opened);
        assert!(!playback.is_live && !playback.is_playing);
    }
}
