//! Knows where animals, shells, swings and parts of fireworks were when.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use bevy::math::{Quat, Vec3};
use bevy::platform::collections::HashMap;
use lycan_recording::change::Changes;
use lycan_recording::steps::{GAP, JUMP, SLOW};
use lycan_recording::{MapId, Recording, UnixTime, turn};

/// Is for how long something stays after it was last seen, because older recordings only have it 4 times per second.
const LINGER: Duration = Duration::from_millis(500);

/// Is how many seconds are in one part of the time, of which each knows what was there.
const PART: u64 = 10;

/// Has where everything was, which the oldest recordings don't know.
#[derive(Debug, Default)]
pub(crate) struct Things {
    spots: HashMap<Arc<str>, Vec<Spot>>,
    /// Has the names of everything between its first and its last look, for each part of the time.
    ///
    /// Hours have tens of thousands of things, which are too many to go through in each frame.
    parts: BTreeMap<u64, Vec<Arc<str>>>,
    /// Is the time of the last look at any of them.
    last: UnixTime,
}

/// Is where something stood for some time.
#[derive(Debug)]
struct Spot {
    since: UnixTime,
    until: UnixTime,
    place: Vec3,
    /// Is a quaternion, which would need more memory as a `Quat`.
    turn: [f32; 4],
}

/// Is where a thing is at a moment.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Something {
    /// Has its kind and a number, such as `duck 3f2a91c0`.
    pub(crate) name: Arc<str>,
    /// Is in meters.
    pub(crate) place: Vec3,
    /// Is with y up.
    pub(crate) turn: Quat,
}

/// Returns the number of the part that a time since 1970 is in.
fn part(time: Duration) -> u64 {
    time.as_secs() / PART
}

impl Things {
    /// Reads where everything was on a map, with the turns that changes have.
    pub(super) fn read(
        changes: &Changes,
        texts: &[Arc<str>],
        things: &Recording,
        map: MapId,
    ) -> Self {
        let names: Vec<Arc<str>> = things.names().iter().map(|name| (**name).into()).collect();
        let mut found = Things::default();
        let mut turns: HashMap<&str, Quat> = HashMap::new();
        let mut next = 0;
        for index in 0..things.len() {
            let (capture, entries) = things.capture(index);
            while next < changes.len() && changes.get(next).0.time() <= capture.time() {
                let turned = changes.get(next).1.iter().filter_map(turn::read);
                turns.extend(turned.filter_map(|(name, turn)| Some((&**texts.get(name)?, turn))));
                next += 1;
            }
            if capture.map() != map {
                continue;
            }
            for entry in entries {
                // A recording that was cut off can miss the last name.
                let name = entry.player().and_then(|id| names.get(id.index()));
                if let Some(name) = name {
                    let turn = turns.get(&**name).copied();
                    let turn =
                        turn.unwrap_or_else(|| Quat::from_rotation_y(entry.yaw().to_radians()));
                    found.add(name, capture.time(), entry.place(), turn);
                }
            }
        }
        found
    }

    /// Adds where something is at a time, which must not be earlier than the last one.
    pub(crate) fn add(&mut self, name: &Arc<str>, time: UnixTime, place: Vec3, turn: Quat) {
        self.last = self.last.max(time);
        let spots = self.spots.entry(Arc::clone(name)).or_default();
        let turn = turn.to_array();
        let now = part(time.since_epoch());
        let known = spots.last().map(|last| part(last.until.since_epoch()) + 1);
        for new in known.unwrap_or(now)..=now {
            self.parts.entry(new).or_default().push(Arc::clone(name));
        }
        match spots.last_mut() {
            Some(last)
                if (last.place, last.turn) == (place, turn) && time.since(last.until) <= GAP =>
            {
                last.until = time;
            }
            _ => spots.push(Spot {
                since: time,
                until: time,
                place,
                turn,
            }),
        }
    }

    /// Returns the place and the turn of something at a time since 1970, in meters with y up.
    pub(crate) fn find(&self, name: &str, time: Duration) -> Option<(Vec3, Quat)> {
        between(self.spots.get(name)?, time)
    }

    /// Returns the time since 1970 from which something stood where it was last.
    pub(crate) fn rests(&self, name: &str) -> Option<Duration> {
        let spots = self.spots.get(name)?;
        let last = spots.last()?;
        // A pause of the recording starts a new spot at the same place.
        let still = spots.iter().rev();
        let still = still.take_while(|spot| spot.place == last.place);
        Some(still.last()?.since.since_epoch())
    }

    /// Returns everything that is there at a time since 1970, in no particular order.
    pub(crate) fn at(&self, time: Duration) -> impl Iterator<Item = Something> {
        // A long recording has thousands of rockets, and nearly all of them are gone.
        let there = self.during(time.saturating_sub(LINGER), time);
        there.filter_map(move |stay| {
            let (place, turn) = self.find(stay.name, time)?;
            Some(Something {
                name: Arc::clone(stay.name),
                place,
                turn,
            })
        })
    }
}

/// Is something between two looks, when it was there for the first and for the last time.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Stay<'a> {
    pub(crate) name: &'a Arc<str>,
    /// Are times since 1970.
    pub(crate) begin: Duration,
    pub(crate) end: Duration,
    /// Says whether a later look found it gone, which the running game may still tell.
    pub(crate) is_over: bool,
}

impl Things {
    /// Returns everything that was there at some time between two times since 1970.
    pub(crate) fn during(&self, from: Duration, to: Duration) -> impl Iterator<Item = Stay<'_>> {
        let first = part(from);
        let parts = self.parts.range(first..=part(to).max(first));
        let names = parts.flat_map(|(part, names)| names.iter().map(move |name| (*part, name)));
        names.filter_map(move |(number, name)| {
            let spots = self.spots.get(name)?;
            let begin = spots.first()?.since.since_epoch();
            let end = spots.last()?.until;
            let is_over = self.last > end;
            let end = end.since_epoch();
            // Something is in all parts of its time, and only counts in the first of them.
            let is_first = number == part(begin).max(first);
            (is_first && begin <= to && end >= from).then_some(Stay {
                name,
                begin,
                end,
                is_over,
            })
        })
    }
}

/// Returns where something is on its way from one spot to the next.
fn between(spots: &[Spot], time: Duration) -> Option<(Vec3, Quat)> {
    let next = spots.partition_point(|spot| spot.since.since_epoch() <= time);
    let last = &spots[next.checked_sub(1)?];
    let (place, turn) = (last.place, Quat::from_array(last.turn));
    let after = spots.get(next);
    // A slow game had not moved on yet when something seemed to stand still for so short a time.
    let is_slow = after.is_some_and(|after| after.since.since(last.since) <= SLOW);
    let left = if is_slow { last.since } else { last.until };
    let gone = time.saturating_sub(left.since_epoch());
    if gone.is_zero() {
        return Some((place, turn));
    }
    match after {
        Some(next) if next.since.since(left) <= GAP => {
            if place.distance(next.place) > JUMP {
                return Some((place, turn));
            }
            let share = gone.div_duration_f32(next.since.since(left));
            let way = Quat::from_array(next.turn);
            Some((place.lerp(next.place, share), turn.slerp(way, share)))
        }
        _ => (gone <= LINGER).then_some((place, turn)),
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::{FRAC_PI_2, PI};

    use super::*;

    fn at(things: &Things, millis: u64) -> Option<(f32, f32)> {
        let found = things.at(Duration::from_millis(millis)).next()?;
        let (_, angle) = found.turn.to_axis_angle();
        Some((found.place.x, angle))
    }

    #[test]
    fn everything_is_found_once_at_any_time() {
        let mut things = Things::default();
        // One is there all the time, one comes back after a long pause, and others come and go.
        let times = |number: u64| match number {
            0 => (0..600).collect::<Vec<u64>>(),
            1 => (95..105).chain(400..402).collect(),
            _ => (number * 20..number * 20 + 15).collect(),
        };
        let all: Vec<(Arc<str>, Vec<u64>)> = (0..25)
            .map(|number| (format!("duck {number}").into(), times(number)))
            .collect();
        for second in 0..600 {
            for (name, _) in all.iter().filter(|(_, times)| times.contains(&second)) {
                let time = UnixTime::from_millis(second * 1000);
                things.add(name, time, Vec3::ZERO, Quat::IDENTITY);
            }
        }
        for from in 0..620 {
            for length in [0, 3, 45] {
                let [from, to] = [from, from + length].map(Duration::from_secs);
                let found = things.during(from, to).map(|stay| Arc::clone(stay.name));
                let mut found: Vec<_> = found.collect();
                found.sort();
                let is_there = |times: &[u64]| {
                    times[0] <= to.as_secs() && times[times.len() - 1] >= from.as_secs()
                };
                let expected = all.iter().filter(|(_, times)| is_there(times));
                let mut expected: Vec<_> = expected.map(|(name, _)| Arc::clone(name)).collect();
                expected.sort();
                assert_eq!(found, expected, "from {from:?} to {to:?}");
            }
        }
    }

    #[test]
    fn a_thing_moves_evenly_in_a_slow_game() {
        let mut things = Things::default();
        // The game only moves on with every second look.
        for look in 0..40 {
            let time = UnixTime::from_millis(1000 + look * 50);
            let place = Vec3::X * (look / 2) as f32;
            things.add(&"duck 1".into(), time, place, Quat::IDENTITY);
        }
        for millis in (1000..2900).step_by(10) {
            let (x, _) = at(&things, millis).unwrap();
            let expected = (millis - 1000) as f32 / 100.0;
            assert!((x - expected).abs() < 1e-3, "{x} at {millis}");
        }
    }

    #[test]
    fn a_thing_moves_smoothly_and_is_gone_later() {
        let mut things = Things::default();
        let duck = "duck 3f2a91c0".into();
        let mut add = |time, x: f32, angle| {
            let turn = Quat::from_rotation_y(angle);
            things.add(&duck, UnixTime::from_millis(time), Vec3::X * x, turn);
        };
        add(1000, 1.0, 0.0);
        add(1250, 1.0, 0.0);
        add(1500, 2.0, FRAC_PI_2);
        add(1550, 90.0, FRAC_PI_2);
        // It comes back where it left.
        add(9000, 90.0, FRAC_PI_2);
        assert_eq!(things.spots[&duck].len(), 4);
        let during = |from, to| {
            let (from, to) = (Duration::from_millis(from), Duration::from_millis(to));
            things.during(from, to).count()
        };
        assert_eq!(
            [during(1, 999), during(1, 1000), during(9001, 9999)],
            [0, 1, 0]
        );
        assert_eq!(at(&things, 999), None);
        assert_eq!(at(&things, 1200), Some((1.0, 0.0)));
        let (x, angle) = at(&things, 1375).unwrap();
        assert!((x - 1.5).abs() < 1e-4 && (angle - PI / 4.0).abs() < 1e-3);
        assert_eq!(at(&things, 1540).unwrap().0, 2.0);
        assert_eq!(at(&things, 2050).unwrap().0, 90.0);
        assert_eq!(at(&things, 2051), None);
        assert_eq!(at(&things, 9000).unwrap().0, 90.0);
    }
}
