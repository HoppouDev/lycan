//! Works out who was there when, and since when they move or stand still.

use std::ops::RangeInclusive;

use crate::words::{CROWD, MOVING, joined, left};
use bevy::math::Vec3;
use lycan_recording::Recording;

use crate::steps::{GAP, place};
use crate::text::long;

/// Is how many milliseconds apart people are looked at.
///
/// The noise of a single capture would make everyone move all the time.
const STEP: u64 = 500;

/// Is what someone does from a moment on.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Change {
    /// Is in milliseconds since the first capture.
    time: u32,
    is_moving: bool,
}

/// Is a time at which someone was there without a break.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Visit {
    /// Is in milliseconds since the first capture, from when they were first seen to the last time.
    pub(crate) time: RangeInclusive<u32>,
    /// Is false when they were there before the recording started.
    pub(crate) has_joined: bool,
    /// Is false when they were still there at the end.
    pub(crate) has_left: bool,
    changes: Vec<Change>,
}

/// Is what someone does at a moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Doing {
    pub(crate) is_moving: bool,
    /// Is how long they have been doing it, in milliseconds.
    pub(crate) time: u32,
    /// Is set when they already did it when they were first seen.
    pub(crate) at_least: bool,
}

/// Tells that people came or went at the same moment.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Event {
    /// Is in milliseconds since the first capture.
    pub(crate) time: u32,
    pub(crate) has_joined: bool,
    /// Has everyone with the milliseconds they were there, if those are known.
    pub(crate) people: Vec<(u16, Option<u32>)>,
}

/// Has every visit of everyone to a map.
#[derive(Debug, Default)]
pub(crate) struct Diary {
    /// Has the visits of each player, the first ones first.
    visits: Vec<Vec<Visit>>,
    /// Is in the order of time.
    events: Vec<Event>,
}

/// Is where someone was at the last look.
#[derive(Clone, Copy)]
struct Seen {
    look: usize,
    place: Vec3,
}

impl Diary {
    /// Goes through a whole recording, which takes a fraction of a second even for hours.
    pub(crate) fn read(recording: &Recording, map: u32) -> Self {
        let mut visits: Vec<Vec<Visit>> = vec![Vec::new(); recording.names().len()];
        let mut seen: Vec<Option<Seen>> = vec![None; visits.len()];
        let Some(last) = recording.len().checked_sub(1) else {
            return Diary::default();
        };
        let begin = recording.capture(0).0.unix_ms;
        let (mut look, mut before) = (0, 0);
        for index in 0..=last {
            let (capture, entries) = recording.capture(index);
            let now = capture.unix_ms.saturating_sub(begin);
            let passed = now - before;
            if index > 0 && index < last && passed < STEP {
                continue;
            }
            // After a gap, nobody knows what people did in between.
            look += if passed > GAP { 2 } else { 1 };
            let entries = entries.iter().filter(|_| capture.map == map);
            for entry in entries {
                let player = entry.player as usize;
                let (Some(visits), Some(seen)) = (visits.get_mut(player), seen.get_mut(player))
                else {
                    continue;
                };
                let place = place(entry);
                let last = seen.replace(Seen { look, place });
                match (last.filter(|last| last.look + 1 == look), visits.last_mut()) {
                    (Some(last), Some(visit)) => {
                        let meters = last.place.distance(place);
                        let is_moving = meters * 1000.0 >= MOVING * passed.max(1) as f32;
                        visit.go_on(before as u32, now as u32, is_moving);
                    }
                    _ => visits.push(Visit {
                        time: now as u32..=now as u32,
                        has_joined: index > 0,
                        has_left: true,
                        changes: vec![Change {
                            time: now as u32,
                            is_moving: false,
                        }],
                    }),
                }
            }
            before = now;
        }
        for visit in visits.iter_mut().filter_map(|visits| visits.last_mut()) {
            visit.has_left = u64::from(*visit.time.end()) < before;
        }
        let events = events(&visits);
        Diary { visits, events }
    }

    /// Returns all visits of someone.
    pub(crate) fn visits(&self, player: u16) -> &[Visit] {
        let visits = self.visits.get(usize::from(player));
        visits.map_or(&[], Vec::as_slice)
    }

    /// Returns the visit of someone at a moment, if they were there.
    pub(crate) fn visit(&self, player: u16, moment: u32) -> Option<&Visit> {
        let visits = self.visits(player);
        let next = visits.partition_point(|visit| *visit.time.start() <= moment);
        let visit = visits.get(next.checked_sub(1)?)?;
        visit.time.contains(&moment).then_some(visit)
    }

    /// Returns when someone who is not there left, and when they come next.
    pub(crate) fn around(&self, player: u16, moment: u32) -> (Option<u32>, Option<u32>) {
        let visits = self.visits(player);
        let next = visits.partition_point(|visit| *visit.time.start() <= moment);
        let last = next.checked_sub(1).map(|last| *visits[last].time.end());
        (last, visits.get(next).map(|visit| *visit.time.start()))
    }

    /// Returns the moment closest to this one at which someone was there.
    pub(crate) fn nearest(&self, player: u16, moment: u32) -> Option<u32> {
        let nearest = |visit: &Visit| moment.clamp(*visit.time.start(), *visit.time.end());
        let moments = self.visits(player).iter().map(nearest);
        moments.min_by_key(|other| other.abs_diff(moment))
    }

    /// Returns everything that happened up to a moment, the first first.
    pub(crate) fn events(&self, moment: u32) -> &[Event] {
        let count = self.events.partition_point(|event| event.time <= moment);
        &self.events[..count]
    }
}

impl Visit {
    /// Adds what someone did since the look `before`.
    fn go_on(&mut self, before: u32, now: u32, is_moving: bool) {
        self.time = *self.time.start()..=now;
        if self
            .changes
            .last()
            .is_some_and(|last| last.is_moving != is_moving)
        {
            // Someone who moves right away never stood still.
            self.changes.retain(|change| change.time < before);
            self.changes.push(Change {
                time: before,
                is_moving,
            });
        }
    }

    /// Returns what they did at a moment of this visit.
    pub(crate) fn doing(&self, moment: u32) -> Doing {
        let next = self.changes.partition_point(|change| change.time <= moment);
        let change = self.changes[next.saturating_sub(1)];
        Doing {
            is_moving: change.is_moving,
            time: moment.saturating_sub(change.time),
            at_least: next <= 1,
        }
    }
}

impl Event {
    /// Writes what happened. A crowd is only counted.
    pub(crate) fn text<'a>(&self, name: impl Fn(u16) -> &'a str) -> String {
        match (self.people.as_slice(), self.has_joined) {
            ([(player, _)], true) => joined(name(*player)),
            // Less than a second would show as no time at all.
            ([(player, Some(time @ 1000..))], false) => {
                format!(
                    "{} after {}",
                    left(name(*player), None),
                    long(u64::from(*time))
                )
            }
            ([(player, _)], false) => left(name(*player), None),
            (people, true) => format!("{} people joined", people.len()),
            (people, false) => format!("{} people left", people.len()),
        }
    }
}

/// Returns everything that happened, in the order of time.
fn events(visits: &[Vec<Visit>]) -> Vec<Event> {
    let mut events = Vec::new();
    for (player, visits) in (0..).zip(visits) {
        for visit in visits {
            let (start, end) = (*visit.time.start(), *visit.time.end());
            if visit.has_joined {
                events.push((start, true, player, None));
            }
            if visit.has_left {
                let time = visit.has_joined.then_some(end - start);
                events.push((end, false, player, time));
            }
        }
    }
    events.sort_unstable();
    let same = |a: &(u32, bool, u16, _), b: &(u32, bool, u16, _)| (a.0, a.1) == (b.0, b.1);
    let mut together = Vec::new();
    for group in events.chunk_by(same) {
        // Fewer people get an entry each, because their names say more.
        let size = if group.len() >= CROWD { group.len() } else { 1 };
        together.extend(group.chunks(size).map(|people| {
            Event {
                time: people[0].0,
                has_joined: people[0].1,
                people: people
                    .iter()
                    .map(|&(.., player, time)| (player, time))
                    .collect(),
            }
        }));
    }
    together
}

#[cfg(test)]
mod tests {
    use bevy::math::vec3;

    use super::*;
    use crate::steps::tests::recording;

    /// Returns 20 s of two people.
    ///
    /// One walks from 5 to 10 s, and the other is only there from 4 to 8 s and again from 15 s on.
    fn diary() -> Diary {
        let people: Vec<Vec<(i32, Vec3)>> = (0..=400)
            .map(|i| {
                let x = (i as f32 * 0.05).clamp(5.0, 10.0);
                let mut people = vec![(3, vec3(x, 0.0, 0.0))];
                if (80..=160).contains(&i) || i >= 300 {
                    people.push((7, Vec3::ONE));
                }
                people
            })
            .collect();
        let captures: Vec<_> = (0..)
            .zip(&people)
            .map(|(i, people)| (i * 50, 0, &people[..]))
            .collect();
        Diary::read(&recording(&captures), 0)
    }

    #[test]
    fn a_visit_ends_when_someone_is_not_there() {
        let diary = diary();
        let times: Vec<_> = diary
            .visits(7)
            .iter()
            .map(|visit| visit.time.clone())
            .collect();
        assert_eq!(times, [4000..=8000, 15_000..=20_000]);
        let is_there = [3999, 4000, 8000, 8001, 15_000].map(|time| diary.visit(7, time).is_some());
        assert_eq!(is_there, [false, true, true, false, true]);
        assert_eq!(diary.visits(3).len(), 1);
        assert!(diary.visits(19).is_empty() && diary.visits(999).is_empty());
    }

    #[test]
    fn standing_still_counts_from_the_last_step() {
        let diary = diary();
        let doing = |moment| diary.visit(3, moment).unwrap().doing(moment);
        let still = |time, at_least| Doing {
            is_moving: false,
            time,
            at_least,
        };
        assert_eq!(doing(3000), still(3000, true));
        assert!(doing(7000).is_moving);
        assert_eq!(doing(13_000), still(3000, false));
    }

    #[test]
    fn the_nearest_moment_is_at_the_edge_of_a_visit() {
        let diary = diary();
        let nearest = [0, 6000, 9000, 14_000].map(|moment| diary.nearest(7, moment));
        assert_eq!(nearest, [4000, 6000, 8000, 15_000].map(Some));
        assert_eq!(diary.nearest(19, 0), None);
    }

    #[test]
    fn events_leave_out_who_was_there_from_start_to_end() {
        let diary = diary();
        let texts = |moment| -> Vec<String> {
            let events = diary.events(moment).iter();
            events.map(|event| event.text(|_| "Anna")).collect()
        };
        assert_eq!(texts(3999), [""; 0]);
        assert_eq!(
            texts(20_000),
            ["Anna joined", "Anna left after 4 s", "Anna joined"]
        );
    }

    #[test]
    fn a_crowd_is_one_event() {
        let crowd: Vec<_> = (0..8).map(|player| (player, Vec3::ZERO)).collect();
        let captures = [
            (0, 0, &crowd[..]),
            (500, 0, &crowd[..]),
            (1000, 0, &crowd[..1]),
        ];
        let diary = Diary::read(&recording(&captures), 0);
        let texts: Vec<_> = diary
            .events(1000)
            .iter()
            .map(|event| event.text(|_| "Anna"))
            .collect();
        assert_eq!(texts, ["7 people left"]);
    }
}
