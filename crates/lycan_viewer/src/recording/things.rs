//! Knows where animals, shells, swings and parts of fireworks were when.

use std::sync::Arc;
use std::time::Duration;

use bevy::math::{Quat, Vec3};
use bevy::platform::collections::HashMap;
use lycan_recording::change::Changes;
use lycan_recording::steps::{GAP, JUMP};
use lycan_recording::{MapId, Recording, UnixTime, turn};

/// Is for how long something stays after it was last seen, because older recordings only have it 4 times per second.
const LINGER: Duration = Duration::from_millis(500);

/// Has where everything was, which the oldest recordings don't know.
#[derive(Debug, Default)]
pub(crate) struct Things {
    spots: HashMap<Arc<str>, Vec<Spot>>,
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
        self.spots.iter().filter_map(move |(name, spots)| {
            let begin = spots.first()?.since.since_epoch();
            let end = spots.last()?.until;
            let is_over = self.last > end;
            let end = end.since_epoch();
            (begin <= to && end >= from).then_some(Stay {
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
    let gone = time.saturating_sub(last.until.since_epoch());
    if gone.is_zero() {
        return Some((place, turn));
    }
    match spots.get(next) {
        Some(next) if next.since.since(last.until) <= GAP => {
            if place.distance(next.place) > JUMP {
                return Some((place, turn));
            }
            let share = gone.div_duration_f32(next.since.since(last.until));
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
