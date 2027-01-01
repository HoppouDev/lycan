//! Puts the tops of dandelions on the map, and lets people fly away with them.
//!
//! The game only adds them while it runs, so no map has them.

use std::time::Duration;

use bevy::math::Affine3A;
use bevy::prelude::*;
use lycan_recording::gear::Phase;
use lycan_recording::{MapId, PlayerId, UnixTime};
use lycan_render::{Effect, EffectKind, Land, Scenery, Thing};

use super::gear::{curve, seen_from};
use super::wake::on_map;
use crate::playback::{Playback, Someone, everyone_in, place, someone};
use crate::recording::{Motions, Opened};

/// Is the time between two looks at where everyone is.
const STEP: Duration = Duration::from_millis(50);
/// Is how long before a moment it looks for flights after a jump there, which is longer than any of them.
const BEFORE: Duration = Duration::from_secs(30);
/// Is how high the fluffy part is above the ground, in inches.
const FLUFFY: f32 = 85.182;
/// Is how long nothing is left of a dandelion after someone took it along.
const GONE: Duration = Duration::from_secs(1);
/// Is how long a dandelion takes to grow.
const GROWTH: Duration = Duration::from_millis(200);
/// Is how long a dandelion takes to the hand of whoever takes it along, and later to vanish.
const TURN: Duration = Duration::from_millis(250);
/// Is where a dandelion hangs, seen from the feet of whoever flies with it.
const HELD: Vec3 = vec3(6.656, 0.127, 0.0);
/// Is for how long lines show how fast someone flies away.
const LINES: Duration = Duration::from_secs(3);

/// Is the top of a dandelion on the map.
#[derive(Component, Debug)]
pub(crate) struct Top;

/// Remembers who flew with which dandelion.
#[derive(Debug, Default, Resource)]
pub(crate) struct Flights {
    /// Is what is shown, by when it begins, its map and how many dandelions that has.
    of: Option<(UnixTime, MapId, usize)>,
    /// Are the times since 1970 between which all flights are known.
    known: [Duration; 2],
    all: Vec<Flight>,
}

/// Is a flight of somebody with a dandelion.
#[derive(Debug)]
struct Flight {
    player: PlayerId,
    /// Is the number of the dandelion, if somebody took it along near one.
    dandelion: Option<usize>,
    /// Are times since 1970.
    begin: Duration,
    end: Option<Duration>,
    /// Is where the dandelion was at the begin, seen from whoever takes it along.
    start: Affine3A,
    /// Is where it was last, in inches with z up.
    last: Affine3A,
    /// Is where whoever flies with it was last.
    place: Vec3,
    /// Says whether they come down already.
    sinks: bool,
    /// Are how many pieces of fluff and how many lines are due since the last ones, as parts of one.
    due: [f32; 2],
    effects: Vec<Effect>,
}

/// Has everything that says where people fly.
#[derive(Clone, Copy)]
struct Sky<'a> {
    opened: &'a Opened,
    motions: &'a Motions,
    land: &'a Land,
}

/// Finds out who flies with a dandelion up to the shown moment.
pub(crate) fn fly(
    playback: Res<Playback>,
    opened: Option<Res<Opened>>,
    land: Res<Land>,
    mut flights: ResMut<Flights>,
) {
    let Some(opened) = opened else {
        *flights = Flights::default();
        return;
    };
    let motions = opened.motions();
    let sky = Sky {
        opened: &opened,
        motions: &motions,
        land: &land,
    };
    flights.go_to(opened.begin.since_epoch() + playback.moment, sky);
}

/// Puts all dandelions where they are at the shown moment.
pub(crate) fn grow(
    mut commands: Commands,
    playback: Res<Playback>,
    opened: Option<Res<Opened>>,
    (land, scenery, flights): (Res<Land>, Res<Scenery>, Res<Flights>),
    mut tops: Query<(Entity, &mut Transform), With<Top>>,
) {
    let begin = opened.as_ref().map(|opened| opened.begin.since_epoch());
    let now = begin.unwrap_or_default() + playback.moment;
    let whole = land.dandelions().iter().enumerate();
    let whole = whole.filter(|_| *scenery != Scenery::Hidden);
    let whole = whole.map(|(number, place)| sized(*place, flights.size(number, now)));
    let motions = opened.as_ref().map(|opened| opened.motions());
    let sky = opened.as_deref().zip(motions.as_deref());
    let taken = sky.into_iter().flat_map(|(opened, motions)| {
        let sky = Sky {
            opened,
            motions,
            land: &land,
        };
        let taken = flights.all.iter();
        taken.filter_map(move |flight| flight.top(now, sky.rider(flight.player, now)))
    });
    // All of them look the same, so any of them can be anywhere.
    let mut tops = tops.iter_mut();
    for place in whole.chain(taken) {
        let place = seen_from(&Transform::IDENTITY, place);
        match tops.next() {
            Some((_, mut old)) => {
                old.set_if_neq(place);
            }
            None => {
                let thing = Thing(lycan_map::Thing::DANDELION.into());
                commands.spawn((Top, thing, place));
            }
        }
    }
    for (top, _) in tops {
        commands.entity(top).despawn();
    }
}

/// Returns the fluff that all dandelions lose since a time since 1970.
///
/// shortcut: a dandelion also loses some in the second after someone took it, leave that out if it ever stands out.
pub(super) fn shed(land: &Land, scenery: Scenery, since: Duration) -> impl Iterator<Item = Effect> {
    /// Is how much later each dandelion loses a piece than the one before.
    const LATER: Duration = Duration::from_millis(130);
    let all = land.dandelions().iter().zip(0..);
    let all = all.filter(move |_| scenery != Scenery::Hidden);
    all.map(move |(place, number)| Effect {
        kind: EffectKind::Shedding,
        place: *place * Affine3A::from_translation(Vec3::Z * FLUFFY),
        begin: since + LATER * number,
        // Each piece counts on from this.
        seed: number << 24,
    })
}

impl Flights {
    /// Finds out who flew until a time since 1970.
    fn go_to(&mut self, now: Duration, sky: Sky) {
        let begin = sky.opened.begin.since_epoch();
        let first = now.saturating_sub(BEFORE).max(begin);
        let count = sky.land.dandelions().len();
        let of = Some((sky.opened.begin, sky.opened.map, count));
        let [from, until] = self.known;
        if self.of != of || first < from || first > until {
            // Going back a little more must not start over each time.
            let from = first.saturating_sub(BEFORE / 2).max(begin);
            *self = Flights {
                of,
                known: [from; 2],
                all: Vec::new(),
            };
        }
        while self.known[1] + STEP <= now {
            self.known[1] += STEP;
            self.step(self.known[1], sky);
        }
        // This is more than enough for going back and forth.
        let old = now.saturating_sub(BEFORE * 10);
        if self.known[0] < old {
            self.all
                .retain(|flight| flight.end.is_none_or(|end| end > old));
            self.known[0] = old + BEFORE;
        }
    }

    /// Follows everyone for a step that ends at a time since 1970.
    fn step(&mut self, at: Duration, sky: Sky) {
        let people = everyone_in(sky.opened, sky.motions, sky.moment(at));
        for flight in self.all.iter_mut().filter(|flight| flight.end.is_none()) {
            let rider = people.iter().find(|one| one.player == flight.player);
            flight.go_on(at, rider, sky);
        }
        for someone in &people {
            if self.flies(someone.player, at) {
                continue;
            }
            let kit = sky.motions.gear.kit(someone.player);
            let known = kit.and_then(|kit| kit.flies.at(at));
            let begin = match known {
                Some((_, false)) => continue,
                Some((since, true)) => at.saturating_sub(since),
                None if self.rises(someone, at, sky) => at,
                None => continue,
            };
            self.all.push(Flight::new(someone, begin, sky));
        }
    }

    /// Returns whether someone flies away from a whole dandelion, if nothing tells it.
    fn rises(&self, someone: &Someone, at: Duration, sky: Sky) -> bool {
        /// Is how far up someone is a second after the begin, which no jump reaches, in inches.
        const UP: f32 = 250.0;
        /// Is how high above the foot of a dandelion and how far beside it someone can take it.
        const REACH: [f32; 2] = [120.0, 60.0];
        let now = on_map(someone.place);
        let mut all = sky.land.dandelions().iter().enumerate();
        let is_near = all.any(|(number, dandelion)| {
            let aside = now - Vec3::from(dandelion.translation);
            (-5.0..REACH[0]).contains(&aside.z)
                && aside.truncate().length() < REACH[1]
                && self.size(number, at) >= 1.0
        });
        let is_higher = |later: Duration, height: f32| {
            let then = place(sky.opened, sky.moment(at + later), someone.player);
            then.is_some_and(|then| on_map(then).z > now.z + height)
        };
        is_near && is_higher(STEP, 5.0) && is_higher(Duration::from_secs(1), UP)
    }

    /// Returns whether someone flies at a time since 1970.
    pub(super) fn flies(&self, player: PlayerId, at: Duration) -> bool {
        self.all.iter().any(|flight| {
            let is_over = flight.end.is_some_and(|end| end <= at);
            flight.player == player && flight.begin <= at && !is_over
        })
    }

    /// Returns how large a dandelion is at a time since 1970, from 0 to 1.
    fn size(&self, number: usize, at: Duration) -> f32 {
        let taken = self
            .all
            .iter()
            .filter(|flight| flight.dandelion == Some(number) && flight.begin <= at);
        let last = taken.map(|flight| at - flight.begin).min();
        let Some(last) = last else {
            return 1.0;
        };
        last.saturating_sub(GONE).div_duration_f32(GROWTH).min(1.0)
    }

    /// Returns everything around flights that can be seen at a time since 1970.
    pub(super) fn effects(&self, now: Duration) -> impl Iterator<Item = Effect> {
        let all = self.all.iter().flat_map(|flight| &flight.effects);
        all.copied().filter(move |effect| {
            let end = effect.begin + Duration::from_secs_f32(effect.kind.lasts());
            effect.begin <= now && now < end
        })
    }
}

impl Flight {
    /// Lets someone take the nearest dandelion at a time since 1970.
    fn new(someone: &Someone, begin: Duration, sky: Sky) -> Self {
        /// Is how far someone can get until it is known that they fly, in inches.
        const FAR: f32 = 400.0;
        let rider = sky.rider(someone.player, begin);
        let rider = rider.unwrap_or_else(|| stand(someone));
        let all = sky.land.dandelions().iter().enumerate();
        let all = all.map(|(number, place)| {
            let distance = place.translation.distance(rider.translation);
            (distance, number, *place)
        });
        let nearest = all.min_by(|(one, ..), (other, ..)| one.total_cmp(other));
        let nearest = nearest.filter(|(distance, ..)| *distance < FAR);
        let held = Affine3A::from_translation(HELD);
        let start = nearest.map_or(held, |(.., place)| rider.inverse() * place);
        Flight {
            player: someone.player,
            dandelion: nearest.map(|(_, number, _)| number),
            begin,
            end: None,
            start,
            last: rider * start,
            place: rider.translation.into(),
            sinks: false,
            due: [0.0; 2],
            effects: Vec::new(),
        }
    }

    /// Goes on for a step that ends at a time since 1970.
    fn go_on(&mut self, at: Duration, rider: Option<&Someone>, sky: Sky) {
        /// Is how fast someone goes down at least who sinks, in inches per second.
        const SINKING: f32 = 50.0;
        /// Is how long a flight goes on at least.
        const SHORTEST: Duration = Duration::from_secs(1);
        let Some(someone) = rider else {
            self.end = Some(at);
            return;
        };
        let before = self.last;
        let kit = sky.motions.gear.kit(self.player);
        let known = kit.and_then(|kit| kit.flies.at(at));
        self.last = stand(someone) * self.held(at);
        let now = on_map(someone.place);
        let velocity = (now - std::mem::replace(&mut self.place, now)) / STEP.as_secs_f32();
        self.leave(at, before, velocity, sky);
        let up = velocity.z;
        self.end = match known {
            Some((_, true)) => None,
            Some((since, false)) => Some(at.saturating_sub(since).max(self.begin)),
            None => {
                let water = sky.land.water(someone.place);
                let is_wet = water.is_some_and(|water| water > someone.place.y);
                let has_rod = kit.and_then(|kit| kit.phase.at(at));
                let has_rod = has_rod.is_some_and(|(_, phase)| *phase != Phase::Idle);
                // They stand on something or jumped off once they no longer sink.
                let is_down = self.sinks && up > -SINKING / 2.0;
                let is_over = is_wet || has_rod || is_down;
                (is_over && at >= self.begin + SHORTEST).then_some(at)
            }
        };
        self.sinks |= up < -SINKING;
    }

    /// Returns where the dandelion is, seen from whoever flies with it.
    fn held(&self, at: Duration) -> Affine3A {
        let share = at.saturating_sub(self.begin).div_duration_f32(TURN);
        let mut held = self.start;
        let start = held.translation;
        held.translation = start.lerp(HELD.into(), share.min(1.0));
        held
    }

    /// Returns where the dandelion is at a time since 1970, as long as anything is left of it.
    fn top(&self, now: Duration, rider: Option<Affine3A>) -> Option<Affine3A> {
        if now < self.begin {
            return None;
        }
        let Some(end) = self.end.filter(|end| *end <= now) else {
            return Some(rider.map_or(self.last, |rider| rider * self.held(now)));
        };
        let share = (now - end).div_duration_f32(TURN);
        (share < 1.0).then(|| sized(self.last, 1.0 - share))
    }

    /// Lets the dandelion lose fluff on its way of a step, and shows lines where it was taken.
    fn leave(&mut self, at: Duration, before: Affine3A, velocity: Vec3, sky: Sky) {
        let way = Vec3::from(self.last.translation - before.translation);
        let age = at.saturating_sub(self.begin);
        let fluff = way.length() / 100.0 * fluffiness(age.as_secs_f32());
        let share = age.div_duration_f32(LINES);
        // Twice 3 seconds of this is a full rate of 200 per second.
        let rate = curve(
            (2.0 * share.min(1.0 - share)).max(0.0),
            [0.0, 200.0],
            [0.0; 2],
        );
        let place = self.dandelion.map(|number| sky.land.dandelions()[number]);
        let lines = place.map_or(0.0, |_| rate * STEP.as_secs_f32());
        for (sort, new) in [fluff, lines].into_iter().enumerate() {
            let old = self.due[sort];
            let count = (old + new) as u32;
            self.due[sort] = (old + new).fract();
            for number in 1..=count {
                let share = (number as f32 - old) / new;
                let (kind, place) = match (sort, place) {
                    (1, Some(place)) => (EffectKind::Line { velocity }, place),
                    _ => {
                        let aside = Affine3A::from_translation(way * share);
                        let fluffy = Affine3A::from_translation(Vec3::Z * FLUFFY);
                        (EffectKind::Fluff, aside * before * fluffy)
                    }
                };
                self.effects.push(Effect {
                    kind,
                    place,
                    begin: at - STEP + STEP.mul_f32(share),
                    seed: (self.effects.len() as u32).wrapping_mul(0x9e37_79b9)
                        ^ self.begin.subsec_nanos(),
                });
            }
        }
    }
}

impl Sky<'_> {
    /// Returns the moment of a time since 1970.
    fn moment(&self, at: Duration) -> Duration {
        at.saturating_sub(self.opened.begin.since_epoch())
    }

    /// Returns where someone is at a time since 1970, in inches with z up.
    fn rider(&self, player: PlayerId, at: Duration) -> Option<Affine3A> {
        let found = someone(self.opened, self.moment(at), player)?;
        let tilt = self.motions.tilt(player, at);
        Some(stand(&Someone { tilt, ..found }))
    }
}

/// Returns where someone stands, in inches with z up.
fn stand(someone: &Someone) -> Affine3A {
    let [down, right] = someone.tilt.to_array().map(f32::to_radians);
    let tilt = Quat::from_rotation_y(down) * Quat::from_rotation_x(right);
    let turn = Quat::from_rotation_z(someone.yaw) * tilt;
    Affine3A::from_rotation_translation(turn, on_map(someone.place))
}

/// Returns how many pieces of fluff a dandelion loses on 100 inches, some seconds after the start.
///
/// The game only does this for the player at its computer, and lets those of others lose 12 all the time.
fn fluffiness(seconds: f32) -> f32 {
    /// Is the share of 6 seconds at which it loses less quickly than before, and how much that still is.
    const BEND: [f32; 2] = [0.295_31, 0.491_53];
    let share = (seconds / 6.0).min(1.0);
    let left = if share < BEND[0] {
        curve(share / BEND[0], [1.0, BEND[1]], [0.0, -1.667_94 * BEND[0]])
    } else {
        let wide = 1.0 - BEND[0];
        let slopes = [-1.667_94 * wide, -0.426_67 * wide];
        curve((share - BEND[0]) / wide, [BEND[1], 0.0], slopes)
    };
    0.2 + 11.8 * left
}

/// Returns a place at which everything is smaller, but never nothing at all.
fn sized(place: Affine3A, size: f32) -> Affine3A {
    place * Affine3A::from_scale(Vec3::splat(size.max(0.001)))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Arc;

    use lycan_recording::METERS;
    use lycan_recording::gear::Gear;
    use lycan_recording::samples::recording;

    use super::*;

    /// Is when the recording starts, in milliseconds.
    const BEGIN: u64 = 1_000_000;

    /// Returns someone who stands beside a dandelion, flies up from 10 seconds on and comes down again 4 seconds later.
    ///
    /// The dandelion is at the middle of the map, and they fly to the east.
    fn open() -> (Opened, Land) {
        let place = |i: u64| {
            let since = i.saturating_sub(200) as f32 / 20.0;
            let height = 500.0 * since.min(4.0 - since.min(4.0));
            [(0, vec3(20.0 + 200.0 * since.min(4.0), height, 0.0) * METERS)]
        };
        let places: Vec<_> = (0..800).map(place).collect();
        let captures = (0..).zip(&places);
        let captures: Vec<_> = captures
            .map(|(i, place)| (BEGIN + i * 50, 0, &place[..]))
            .collect();
        let recording = Arc::new(recording(&captures));
        let opened = Opened::new(PathBuf::new(), recording, MapId::default());
        let land = Land::of(&[]).with_dandelion(Vec3::ZERO);
        (opened.unwrap(), land)
    }

    fn time(millis: u64) -> Duration {
        Duration::from_millis(BEGIN + millis)
    }

    /// Goes to a moment in milliseconds.
    fn go(flights: &mut Flights, motions: &Motions, (opened, land): &(Opened, Land), at: u64) {
        let sky = Sky {
            opened,
            motions,
            land,
        };
        flights.go_to(time(at), sky);
    }

    /// Returns all flights up to a moment in milliseconds, of which nothing is recorded.
    fn guessed(at: u64) -> Flights {
        let mut flights = Flights::default();
        go(&mut flights, &Motions::default(), &open(), at);
        flights
    }

    #[test]
    fn a_flight_is_guessed_from_places() {
        let flights = guessed(20_000);
        let [flight] = &flights.all[..] else {
            panic!("{:?} is not one flight", flights.all);
        };
        let begin = flight.begin.as_millis() as u64 - BEGIN;
        assert!((9_950..10_100).contains(&begin), "{begin}");
        let end = flight.end.unwrap().as_millis() as u64 - BEGIN;
        assert!((14_000..14_200).contains(&end), "{end}");
        assert!(!flights.flies(PlayerId::YOU, time(9_000)));
        assert!(flights.flies(PlayerId::YOU, time(12_000)));
        assert!(!flights.flies(PlayerId::YOU, time(15_000)));
    }

    #[test]
    fn the_system_finds_flights_too() {
        let (opened, land) = open();
        let mut playback = Playback::default();
        playback.moment = Duration::from_secs(12);
        let mut app = App::new();
        app.insert_resource(playback)
            .insert_resource(opened)
            .insert_resource(land)
            .init_resource::<Flights>()
            .add_systems(Update, fly);
        app.update();
        assert_eq!(app.world().resource::<Flights>().all.len(), 1);
    }

    #[test]
    fn a_recorded_flight_needs_no_guess() {
        let mut motions = Motions::default();
        let all = [(0, false), (11_000, true), (12_500, false)];
        for (at, flies) in all {
            let at = UnixTime::from_millis(BEGIN + at);
            motions.gear.add(PlayerId::YOU, at, Gear::Flies(flies));
        }
        let mut flights = Flights::default();
        go(&mut flights, &motions, &open(), 20_000);
        let found: Vec<_> = flights.all.iter().map(|one| (one.begin, one.end)).collect();
        assert_eq!(found, [(time(11_000), Some(time(12_500)))]);
    }

    #[test]
    fn a_dandelion_grows_back_a_second_after_the_start() {
        let flights = guessed(20_000);
        let begin = flights.all[0].begin;
        let size = |millis| flights.size(0, begin + Duration::from_millis(millis));
        assert_eq!(flights.size(0, time(5_000)), 1.0);
        assert_eq!([size(0), size(1_000)], [0.0; 2]);
        assert!((size(1_100) - 0.5).abs() < 1e-3);
        assert_eq!(size(1_200), 1.0);
    }

    #[test]
    fn whoever_flies_takes_the_top_along() {
        let sample = open();
        let flights = guessed(12_000);
        let motions = Motions::default();
        let sky = Sky {
            opened: &sample.0,
            motions: &motions,
            land: &sample.1,
        };
        let flight = &flights.all[0];
        let top = |at| {
            let rider = sky.rider(flight.player, at).unwrap();
            let top = flight.top(at, Some(rider)).unwrap();
            Vec3::from(top.translation - rider.translation)
        };
        // It is 20 inches to the west at first.
        let begin = top(flight.begin);
        assert!(begin.abs_diff_eq(Vec3::X * -20.0, 15.0), "{begin}");
        let later = top(time(12_000));
        assert!(later.abs_diff_eq(HELD, 1e-2), "{later}");
    }

    #[test]
    fn the_top_shrinks_where_it_was_let_go() {
        let flights = guessed(20_000);
        let flight = &flights.all[0];
        let end = flight.end.unwrap();
        let half = flight.top(end + TURN / 2, None).unwrap();
        assert_eq!(half.translation, flight.last.translation);
        let (size, ..) = half.to_scale_rotation_translation();
        assert!(size.abs_diff_eq(Vec3::splat(0.5), 1e-3), "{size}");
        assert!(flight.top(end + TURN, None).is_none());
    }

    #[test]
    fn lines_fly_with_the_rider() {
        let flights = guessed(20_000);
        let lines = flights.all[0].effects.iter();
        let lines = lines.filter_map(|effect| match effect.kind {
            EffectKind::Line { velocity } => Some((velocity, effect.place.translation)),
            _ => None,
        });
        let lines: Vec<_> = lines.collect();
        // These are 3 seconds with 100 per second on average.
        assert!((280..320).contains(&lines.len()), "{} lines", lines.len());
        let (velocity, place) = lines[100];
        assert!(
            velocity.abs_diff_eq(vec3(200.0, 0.0, 500.0), 1.0),
            "{velocity}"
        );
        assert_eq!(Vec3::from(place), Vec3::ZERO);
    }

    #[test]
    fn fluff_gets_less_on_the_way() {
        assert!((fluffiness(0.0) - 12.0).abs() < 1e-4);
        assert!((fluffiness(1.771_86) - 6.0).abs() < 1e-2);
        assert!((fluffiness(9.0) - 0.2).abs() < 1e-4);
        let fluff = guessed(20_000).all[0]
            .effects
            .iter()
            .filter(|effect| effect.kind == EffectKind::Fluff)
            .count();
        assert!((100..260).contains(&fluff), "{fluff} pieces");
    }

    #[test]
    fn a_jump_finds_the_same_flight() {
        let sample = open();
        let motions = Motions::default();
        let mut played = Flights::default();
        for at in (0..13_000).step_by(33) {
            go(&mut played, &motions, &sample, at);
        }
        let mut jumped = Flights::default();
        go(&mut jumped, &motions, &sample, 30_000);
        go(&mut jumped, &motions, &sample, 13_000);
        let (one, other) = (&played.all[0], &jumped.all[0]);
        assert_eq!(one.begin, other.begin);
        let at = |flights: &Flights| flights.effects(time(12_900)).collect::<Vec<_>>();
        assert!(!at(&played).is_empty());
        assert_eq!(at(&played), at(&jumped));
    }
}
