//! Works out who was there when, and since when they move or stand still.

use std::ops::RangeInclusive;
use std::time::Duration;

use bevy::math::Vec3;
use lycan_recording::steps::GAP;
use lycan_recording::{MapId, Moment, PlayerId, Recording};

use crate::text::long;
use crate::words::{CROWD, MOVING, joined, left};

/// Is how far apart people are looked at.
///
/// The noise of a single capture would make everyone move all the time.
const STEP: Duration = Duration::from_millis(500);

/// Tells whether someone goes somewhere.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Behavior {
    Moving,
    Still,
}

impl Behavior {
    /// Returns what someone did who needed this much time from one place to another.
    fn between(from: Vec3, to: Vec3, time: Duration) -> Self {
        let millis = time.as_millis().max(1) as f32;
        match from.distance(to) * 1000.0 >= MOVING * millis {
            true => Behavior::Moving,
            false => Behavior::Still,
        }
    }
}

/// Is what someone does from a moment on.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Change {
    time: Moment,
    behavior: Behavior,
}

/// Is a time at which someone was there without a break.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Visit {
    /// Is from when they were first seen to the last time.
    pub(crate) time: RangeInclusive<Moment>,
    /// Is false when they were there before the recording started.
    pub(crate) has_joined: bool,
    /// Is false when they were still there at the end.
    pub(crate) has_left: bool,
    changes: Vec<Change>,
}

/// Is what someone does at a moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Doing {
    pub(crate) behavior: Behavior,
    /// Is how long they have been doing it.
    pub(crate) time: Duration,
    /// Is set when they already did it when they were first seen.
    pub(crate) at_least: bool,
}

/// Tells that people came or went at the same moment.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Event {
    pub(crate) time: Moment,
    pub(crate) has_joined: bool,
    /// Has everyone with how long they were there, if that is known.
    pub(crate) people: Vec<(PlayerId, Option<Duration>)>,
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
    pub(crate) fn read(recording: &Recording, map: MapId) -> Self {
        let mut visits: Vec<Vec<Visit>> = vec![Vec::new(); recording.names().len()];
        let mut seen: Vec<Option<Seen>> = vec![None; visits.len()];
        let Some(last) = recording.len().checked_sub(1) else {
            return Diary::default();
        };
        let (mut look, mut before) = (0, Moment::BEGIN);
        for index in 0..=last {
            let (capture, entries) = recording.capture(index);
            let now = capture.time().moment(recording.begin());
            let passed = now.since(before);
            if index > 0 && index < last && passed < STEP {
                continue;
            }
            // After a gap, nobody knows what people did in between.
            look += if passed > GAP { 2 } else { 1 };
            let entries = entries.iter().filter(|_| capture.map() == map);
            for (player, place) in entries.filter_map(|it| Some((it.player()?, it.place()))) {
                let at = player.index();
                let (Some(visits), Some(seen)) = (visits.get_mut(at), seen.get_mut(at)) else {
                    continue;
                };
                let last = seen.replace(Seen { look, place });
                match (last.filter(|last| last.look + 1 == look), visits.last_mut()) {
                    (Some(last), Some(visit)) => {
                        visit.go_on(before, now, Behavior::between(last.place, place, passed));
                    }
                    _ => visits.push(Visit::start(now, index > 0)),
                }
            }
            before = now;
        }
        for visit in visits.iter_mut().filter_map(|visits| visits.last_mut()) {
            visit.has_left = *visit.time.end() < before;
        }
        let events = events(&visits);
        Diary { visits, events }
    }

    /// Returns all visits of someone.
    pub(crate) fn visits(&self, player: PlayerId) -> &[Visit] {
        let visits = self.visits.get(player.index());
        visits.map_or(&[], Vec::as_slice)
    }

    /// Returns the visit of someone at a moment, if they were there.
    pub(crate) fn visit(&self, player: PlayerId, moment: Moment) -> Option<&Visit> {
        let visits = self.visits(player);
        let next = visits.partition_point(|visit| *visit.time.start() <= moment);
        let visit = visits.get(next.checked_sub(1)?)?;
        visit.time.contains(&moment).then_some(visit)
    }

    /// Returns when someone who is not there left, and when they come next.
    pub(crate) fn around(
        &self,
        player: PlayerId,
        moment: Moment,
    ) -> (Option<Moment>, Option<Moment>) {
        let visits = self.visits(player);
        let next = visits.partition_point(|visit| *visit.time.start() <= moment);
        let last = next.checked_sub(1).map(|last| *visits[last].time.end());
        (last, visits.get(next).map(|visit| *visit.time.start()))
    }

    /// Returns the moment closest to this one at which someone was there.
    pub(crate) fn nearest(&self, player: PlayerId, moment: Moment) -> Option<Moment> {
        let nearest = |visit: &Visit| moment.clamp(*visit.time.start(), *visit.time.end());
        let moments = self.visits(player).iter().map(nearest);
        moments.min_by_key(|other| other.since(moment) + moment.since(*other))
    }

    /// Returns everything that happened up to a moment, the first first.
    pub(crate) fn events(&self, moment: Moment) -> &[Event] {
        let count = self.events.partition_point(|event| event.time <= moment);
        &self.events[..count]
    }
}

impl Visit {
    /// Creates a visit of someone who was seen for the first time.
    fn start(now: Moment, has_joined: bool) -> Self {
        Visit {
            time: now..=now,
            has_joined,
            has_left: true,
            changes: vec![Change {
                time: now,
                behavior: Behavior::Still,
            }],
        }
    }

    /// Adds what someone did since the look `before`.
    fn go_on(&mut self, before: Moment, now: Moment, behavior: Behavior) {
        self.time = *self.time.start()..=now;
        let last = self.changes.last();
        if last.is_some_and(|last| last.behavior != behavior) {
            // Someone who moves right away never stood still.
            self.changes.retain(|change| change.time < before);
            self.changes.push(Change {
                time: before,
                behavior,
            });
        }
    }

    /// Returns what they did at a moment of this visit.
    pub(crate) fn doing(&self, moment: Moment) -> Doing {
        let next = self.changes.partition_point(|change| change.time <= moment);
        let change = self.changes[next.saturating_sub(1)];
        Doing {
            behavior: change.behavior,
            time: moment.since(change.time),
            at_least: next <= 1,
        }
    }
}

impl Event {
    /// Writes what happened. A crowd is only counted.
    pub(crate) fn text<'a>(&self, name: impl Fn(PlayerId) -> &'a str) -> String {
        match (self.people.as_slice(), self.has_joined) {
            ([(player, _)], true) => joined(name(*player)),
            // Less than a second would show as no time at all.
            ([(player, Some(time))], false) if time.as_secs() > 0 => {
                format!("{} after {}", left(name(*player)), long(*time))
            }
            ([(player, _)], false) => left(name(*player)),
            (people, true) => format!("{} people joined", people.len()),
            (people, false) => format!("{} people left", people.len()),
        }
    }
}

/// Returns everything that happened, in the order of time.
fn events(visits: &[Vec<Visit>]) -> Vec<Event> {
    let mut events = Vec::new();
    for (index, visits) in visits.iter().enumerate() {
        let Some(player) = PlayerId::new(index) else {
            break;
        };
        for visit in visits {
            let (start, end) = (*visit.time.start(), *visit.time.end());
            if visit.has_joined {
                events.push((start, true, player, None));
            }
            if visit.has_left {
                let time = visit.has_joined.then(|| end.since(start));
                events.push((end, false, player, time));
            }
        }
    }
    events.sort_unstable();
    let mut together = Vec::new();
    for group in events.chunk_by(|a, b| (a.0, a.1) == (b.0, b.1)) {
        // Fewer people get an entry each, because their names say more.
        let size = if group.len() >= CROWD { group.len() } else { 1 };
        together.extend(group.chunks(size).map(|people| {
            let (time, has_joined, ..) = people[0];
            let people = people.iter().map(|&(.., player, time)| (player, time));
            Event {
                time,
                has_joined,
                people: people.collect(),
            }
        }));
    }
    together
}

#[cfg(test)]
mod tests {
    use bevy::math::vec3;
    use lycan_recording::samples::recording;

    use super::*;

    /// Returns the moment this many milliseconds after the beginning.
    fn at(millis: u32) -> Moment {
        Moment::from_millis(millis)
    }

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
        Diary::read(&recording(&captures), MapId::default())
    }

    #[test]
    fn a_visit_ends_when_someone_is_not_there() {
        let diary = diary();
        let times: Vec<_> = diary
            .visits(7.into())
            .iter()
            .map(|visit| visit.time.clone())
            .collect();
        assert_eq!(times, [at(4000)..=at(8000), at(15_000)..=at(20_000)]);
        let is_there =
            [3999, 4000, 8000, 8001, 15_000].map(|time| diary.visit(7.into(), at(time)).is_some());
        assert_eq!(is_there, [false, true, true, false, true]);
        assert_eq!(diary.visits(3.into()).len(), 1);
        assert!(diary.visits(19.into()).is_empty() && diary.visits(999.into()).is_empty());
    }

    #[test]
    fn standing_still_counts_from_the_last_step() {
        let diary = diary();
        let doing = |moment| {
            let moment = at(moment);
            diary.visit(3.into(), moment).unwrap().doing(moment)
        };
        let still = |time, at_least| Doing {
            behavior: Behavior::Still,
            time: Duration::from_millis(time),
            at_least,
        };
        assert_eq!(doing(3000), still(3000, true));
        assert_eq!(doing(7000).behavior, Behavior::Moving);
        assert_eq!(doing(13_000), still(3000, false));
    }

    #[test]
    fn the_nearest_moment_is_at_the_edge_of_a_visit() {
        let diary = diary();
        let nearest = [0, 6000, 9000, 14_000].map(|moment| diary.nearest(7.into(), at(moment)));
        assert_eq!(
            nearest,
            [4000, 6000, 8000, 15_000].map(|time| Some(at(time)))
        );
        assert_eq!(diary.nearest(19.into(), at(0)), None);
    }

    #[test]
    fn events_leave_out_who_was_there_from_start_to_end() {
        let diary = diary();
        let texts = |moment| -> Vec<String> {
            let events = diary.events(at(moment)).iter();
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
        let diary = Diary::read(&recording(&captures), MapId::default());
        let texts: Vec<_> = diary
            .events(at(1000))
            .iter()
            .map(|event| event.text(|_| "Anna"))
            .collect();
        assert_eq!(texts, ["7 people left"]);
    }
}
