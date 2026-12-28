//! Finds the way that everyone took.

use std::time::Duration;

use bevy::prelude::*;
use lycan_recording::format::Entry;
use lycan_recording::steps::{GAP, beat};

use super::everyone::{Someone, same};
use crate::recording::Opened;

/// Is how long ago the end of a trail is.
const TRAIL: Duration = Duration::from_secs(30);
/// Is farther than anyone moves in a beat without a teleport, in meters, also when they fly.
const TRAIL_JUMP: f32 = 25.0;
/// Is how many straight parts a corner gets, of which more look the same.
const BENDS: usize = 4;
/// Is how many places at the start of a trail change with each moment.
pub(crate) const FRESH: usize = 1 + BENDS;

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

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Arc;

    use lycan_recording::MapId;
    use lycan_recording::samples::recording;

    use super::*;
    use crate::playback::everyone;
    use crate::playback::samples::{at, open};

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
}
