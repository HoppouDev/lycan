//! Remembers what people have stirred up in the last seconds, such as the splashes of their steps.
//!
//! The game doesn't tell this, so it follows from the same rules as in the game.

use std::collections::VecDeque;
use std::time::Duration;

use bevy::math::Affine3A;
use bevy::prelude::*;
use lycan_recording::gear::Phase;
use lycan_recording::motion::{Motion, Setting};
use lycan_recording::{METERS, PlayerId};
use lycan_render::{Cast, Effect, EffectKind, Land};

use super::act::{Act, BEFORE, time};
use super::{Figure, HEAD};
use crate::playback::guess::{DEEP, SHALLOW};
use crate::playback::{Playback, Someone, someone};
use crate::recording::{Kit, Motions, Opened};

/// Is the most time between two looks at where someone is.
const STEP: Duration = Duration::from_millis(50);
/// Is how fast someone has to be to splash when they get into the water, down and to a side in inches per second.
const DIVING: [f32; 2] = [100.0, 340.0];
/// Is how fast someone falls who lands on both of their feet.
const FALLING: f32 = 100.0;
/// Is how deep the water is at most in which a step splashes, in inches.
const PUDDLE: f32 = 8.0;
/// Is how far a foot is from the middle of someone, in inches.
const ASIDE: f32 = 4.0;
/// Is how many inches someone slides for each ball of dust.
const DUSTY: f32 = 100.0 / 15.0;
/// Is the shortest time between two steps of a foot, because an animation for walking can blend with one for running.
const APART: Duration = Duration::from_millis(150);
/// Is the kind of a missed note.
const MISSED: &str = "FAIL";

/// Has what somebody stirred up.
#[derive(Component, Debug, Default)]
pub(crate) struct Wake {
    /// Is the time since 1970 up to which it is known.
    at: Option<Duration>,
    last: Option<Someone>,
    /// Is how fast they moved right before, in inches per second with z up.
    velocity: Vec3,
    is_swimming: bool,
    /// Is how far they slid since the last ball of dust, in inches.
    slid: f32,
    /// Is when the left and the right foot last stepped on something.
    steps: [Option<Duration>; 2],
    /// Says whether the last note was missed.
    has_missed: bool,
    /// Has what ends on its own, with the time since 1970 at which it began.
    stirred: VecDeque<(Duration, EffectKind, Vec3)>,
    /// Has what goes on until something ends it.
    lasting: Option<(Duration, EffectKind, Vec3)>,
}

/// Has everything that says what somebody does.
#[derive(Clone, Copy)]
struct Scene<'a> {
    opened: &'a Opened,
    motions: &'a Motions,
    land: &'a Land,
    cast: &'a Cast,
}

/// Goes on with the wakes of everyone up to the shown moment.
pub(crate) fn leave(
    playback: Res<Playback>,
    opened: Option<Res<Opened>>,
    (cast, land): (Res<Cast>, Res<Land>),
    mut figures: Query<(&Figure, &Act, &mut Wake)>,
) {
    let Some(opened) = opened else {
        return;
    };
    let motions = opened.motions();
    let scene = Scene {
        opened: &opened,
        motions: &motions,
        land: &land,
        cast: &cast,
    };
    let now = opened.begin.since_epoch() + playback.moment;
    figures
        .par_iter_mut()
        .for_each(|(figure, act, mut wake)| wake.go_to(now, figure.0, act, scene));
}

impl Wake {
    /// Returns the wake of a shoe that stepped on a place at a time since 1970, in inches with z up.
    #[cfg(test)]
    pub(crate) fn of_shoe(at: Duration, place: Vec3) -> Self {
        let kind = EffectKind::Print {
            ahead: Vec3::Y,
            normal: Vec3::Z,
            has_shoes: true,
        };
        Wake::of(at, kind, place)
    }

    /// Returns a wake with a single effect that began at a time since 1970, in inches with z up.
    #[cfg(test)]
    pub(crate) fn of(at: Duration, kind: EffectKind, place: Vec3) -> Self {
        Wake {
            stirred: [(at, kind, place)].into(),
            ..Wake::default()
        }
    }

    /// Returns everything that can be seen of it at a time since 1970.
    pub(super) fn effects(&self, now: Duration) -> impl Iterator<Item = Effect> {
        // A bobber may move while its rings go on, which still are the same ones.
        let lasting = self.lasting.iter().map(|lasting| (lasting, 0));
        let all = self.stirred.iter();
        let all = all.map(|stirred| (stirred, stirred.2.x.to_bits()));
        let all = all.chain(lasting).filter(move |((at, ..), _)| *at <= now);
        all.map(|((at, kind, place), other)| Effect {
            kind: *kind,
            place: Affine3A::from_translation(*place),
            begin: *at,
            seed: at.subsec_millis() ^ other,
        })
    }

    /// Finds out what somebody stirred up until a time since 1970.
    ///
    /// shortcut: older prints are missing after a jump, let animations start earlier if that stands out.
    fn go_to(&mut self, now: Duration, player: PlayerId, act: &Act, scene: Scene) {
        if self.at == Some(now) {
            return;
        }
        let start = now.saturating_sub(BEFORE);
        let last = self.at.filter(|at| (start..now).contains(at));
        let from = last.unwrap_or_else(|| {
            *self = Wake::default();
            start
        });
        let kit = scene.motions.gear.kit(player);
        let mut at = from;
        while at < now {
            let next = now.min(at + STEP);
            let before = self.last;
            self.wade(at, next, player, scene);
            if let Some((before, now)) = before.zip(self.last) {
                let slides = kit.and_then(|kit| kit.slides.at(next));
                let slides = slides.is_some_and(|(_, slides)| *slides);
                self.slide([(at, before), (next, now)], slides);
            }
            for (at, event) in act.between(at, next) {
                match &*event.name {
                    "AE_FOOTSTEP" | "step_run" => {
                        let foot = usize::from(!event.text.ends_with('L'));
                        self.tread(at, foot, player, scene);
                    }
                    "fx" if *event.text == *"shake_water" => {
                        if let Some(place) = self.place(at, player, scene) {
                            let head = place + Vec3::Z * HEAD / METERS;
                            self.stirred.push_back((at, EffectKind::Shake, head));
                        }
                    }
                    "fish_launch" => self.leap(at, kit, scene),
                    _ => {}
                }
            }
            for (at, motion) in scene.motions.between(player, time(at), time(next)) {
                self.play(at.since_epoch(), motion, kit);
            }
            at = next;
        }
        self.at = Some(now);
        self.lasting = kit.and_then(|kit| lasting(kit, now));
        self.stirred
            .retain(|(at, kind, _)| *at + Duration::from_secs_f32(kind.lasts()) > now);
    }

    /// Follows somebody for a short time, who may get into the water or land on the ground meanwhile.
    fn wade(&mut self, from: Duration, to: Duration, player: PlayerId, scene: Scene) {
        let find = |at| someone(scene.opened, scene.moment(at), player);
        let last = self.last.take().or_else(|| find(from));
        let (Some(last), Some(now)) = (last, find(to)) else {
            *self = Wake {
                stirred: std::mem::take(&mut self.stirred),
                ..Wake::default()
            };
            return;
        };
        self.last = Some(now);
        let velocity = on_map(now.place - last.place) / (to - from).as_secs_f32();
        let before = std::mem::replace(&mut self.velocity, velocity);
        if before.z < -FALLING && velocity.z > -FALLING / 5.0 {
            for foot in [0, 1] {
                self.tread(to, foot, player, scene);
            }
        }
        let depth = scene.depth(now.place);
        let was_swimming = self.is_swimming;
        self.is_swimming = depth > if was_swimming { SHALLOW } else { DEEP };
        // Whoever joined a moment ago was in the water all the time.
        let is_new = scene.depth(last.place) > DEEP;
        if self.is_swimming && !was_swimming && !is_new && dives(velocity) {
            let place = on_map(now.place) + Vec3::Z * depth;
            let kind = EffectKind::Dive { velocity };
            self.stirred.push_back((to, kind, place));
        }
    }

    /// Leaves dust behind somebody who slides from one place to another.
    fn slide(&mut self, [(from, before), (to, now)]: [(Duration, Someone); 2], slides: bool) {
        if !slides {
            self.slid = 0.0;
            return;
        }
        let way = on_map(now.place - before.place);
        let length = way.length();
        let ahead = Vec2::from_angle(now.yaw).extend(0.0);
        let mut next = DUSTY - self.slid;
        while next <= length {
            let share = next / length;
            let at = from + (to - from).mul_f32(share);
            let place = on_map(before.place) + way * share;
            self.stirred
                .push_back((at, EffectKind::Dust { ahead }, place));
            next += DUSTY;
        }
        self.slid = length - (next - DUSTY);
    }

    /// Lets a foot step on the ground, which is the left one for 0.
    fn tread(&mut self, at: Duration, foot: usize, player: PlayerId, scene: Scene) {
        let is_same = |last: Duration| at.saturating_sub(last) < APART;
        if self.is_swimming || self.steps[foot].is_some_and(is_same) {
            return;
        }
        let Some(now) = someone(scene.opened, scene.moment(at), player) else {
            return;
        };
        self.steps[foot] = Some(at);
        let ahead = Vec2::from_angle(now.yaw);
        let aside = ahead.perp() * if foot == 0 { ASIDE } else { -ASIDE };
        // The view has y up, and the south where the map has the lowest y.
        let below = now.place + vec3(aside.x, 0.0, -aside.y) * METERS;
        if let Some([place, normal]) = scene.land.print(below) {
            let outfit = scene.opened.outfit(player, scene.moment(at));
            let kind = EffectKind::Print {
                ahead: ahead.extend(0.0),
                normal,
                has_shoes: has_shoes(&outfit),
            };
            self.stirred.push_back((at, kind, place));
        }
        let depth = scene.depth(now.place);
        if depth <= 0.0 {
            return;
        }
        let place = on_map(now.place) + aside.extend(depth);
        let kind = match depth < PUDDLE {
            true => EffectKind::Splash,
            false => EffectKind::Ripple,
        };
        self.stirred.push_back((at, kind, place));
    }

    /// Lets a fish leave the water where the bobber is.
    fn leap(&mut self, at: Duration, kit: Option<&Kit>, scene: Scene) {
        let place = kit.and_then(|kit| kit.bobber.between(at));
        let fish = kit.and_then(|kit| kit.catches.at(at)?.1.as_ref());
        let known = fish.and_then(|fish| scene.cast.catch(&fish.kind));
        if let Some(place) = place {
            let is_large = known.is_some_and(|known| known.is_large);
            let kind = EffectKind::Leap { is_large };
            self.stirred.push_back((at, kind, place));
        }
    }

    /// Lets the bobber splash with each hit note.
    fn play(&mut self, at: Duration, motion: &Motion, kit: Option<&Kit>) {
        match motion {
            Motion::Value {
                name,
                value: Setting::Text(kind),
            } if &**name == "fish_input_type" => self.has_missed = &**kind == MISSED,
            // The time of a signal is already the one at which it came.
            Motion::Signal { name, .. } if &**name == "fish_input_pressed" => {
                let place = kit.and_then(|kit| kit.bobber.between(at));
                if let Some(place) = place.filter(|_| !self.has_missed) {
                    let kind = EffectKind::Leap { is_large: false };
                    self.stirred.push_back((at, kind, place));
                }
            }
            _ => {}
        }
    }

    fn place(&self, at: Duration, player: PlayerId, scene: Scene) -> Option<Vec3> {
        let found = someone(scene.opened, scene.moment(at), player);
        found.or(self.last).map(|found| on_map(found.place))
    }
}

impl Scene<'_> {
    /// Returns the moment of a time since 1970.
    fn moment(&self, at: Duration) -> Duration {
        at.saturating_sub(self.opened.begin.since_epoch())
    }

    /// Returns how far below the water a place is, in inches.
    fn depth(&self, place: Vec3) -> f32 {
        let water = self.land.water(place);
        water.map_or(0.0, |water| (water - place.y) / METERS)
    }
}

/// Returns whether an outfit has something on its feet.
fn has_shoes(outfit: &str) -> bool {
    let mut parts = outfit.split_whitespace();
    parts.any(|part| {
        part.strip_prefix("feet=")
            .is_some_and(|shoes| !shoes.is_empty())
    })
}

/// Returns whether someone splashes who gets into the water this fast, in inches per second with z up.
fn dives(velocity: Vec3) -> bool {
    let [down, sideways] = DIVING;
    velocity.z < -down || velocity.truncate().length() > sideways
}

/// Returns what goes on around a bobber in the water.
fn lasting(kit: &Kit, now: Duration) -> Option<(Duration, EffectKind, Vec3)> {
    let (since, phase) = kit.phase.at(now)?;
    let place = kit.bobber.between(now)?;
    let is_biting = kit.bites.at(now).filter(|(_, is_biting)| **is_biting);
    match (phase, is_biting) {
        (Phase::Playing, Some((since, _))) => Some((now - since, EffectKind::Biting, place)),
        (Phase::Waiting, _) => Some((now - since, EffectKind::Waiting, place)),
        _ => None,
    }
}

/// Turns a place or a way into inches with z up.
pub(super) fn on_map(place: Vec3) -> Vec3 {
    vec3(place.x, -place.z, place.y) / METERS
}

/// Turns a rotation with y up into one with z up.
pub(super) fn turn_on_map(turn: Quat) -> Quat {
    Quat::from_xyzw(turn.x, -turn.z, turn.y, turn.w)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use lycan_recording::UnixTime;

    use super::*;

    fn at(millis: u64) -> UnixTime {
        UnixTime::from_millis(millis)
    }

    #[test]
    fn only_notes_that_are_hit_splash() {
        let mut kit = Kit::default();
        kit.bobber.add(at(0), Vec3::X);
        let mut wake = Wake::default();
        for (time, kind) in [(1000, "LEFT"), (2000, "FAIL"), (3000, "UP")] {
            let kind = Motion::Value {
                name: Arc::from("fish_input_type"),
                value: Setting::Text(Arc::from(kind)),
            };
            let pressed = Motion::Signal {
                name: Arc::from("fish_input_pressed"),
                value: None,
                ago: Duration::from_millis(20),
            };
            for motion in [kind, pressed] {
                wake.play(at(time).since_epoch(), &motion, Some(&kit));
            }
        }
        let times = wake.stirred.iter().map(|(at, ..)| at.as_millis());
        assert_eq!(times.collect::<Vec<_>>(), [1000, 3000]);
        // The last one has not happened yet at that time.
        assert_eq!(wake.effects(at(1500).since_epoch()).count(), 1);
    }

    #[test]
    fn dust_is_evenly_spread_over_a_slide() {
        let mut wake = Wake::default();
        let someone = |inches: f32| Someone {
            player: PlayerId::YOU,
            place: Vec3::X * inches * METERS,
            yaw: 0.0,
            tilt: Vec2::ZERO,
        };
        let time = |step: u64| Duration::from_millis(step * 50);
        for step in 0..10 {
            let ends = [step, step + 1].map(|step| (time(step), someone(step as f32 * 10.0)));
            wake.slide(ends, true);
        }
        let places: Vec<_> = wake.stirred.iter().map(|(.., place)| place.x).collect();
        assert_eq!(places.len(), 15, "{places:?}");
        let gaps = places.windows(2).map(|pair| pair[1] - pair[0]);
        assert!(gaps.into_iter().all(|gap| (gap - DUSTY).abs() < 1e-3));
        wake.slide([(time(10), someone(0.0)), (time(11), someone(90.0))], false);
        assert_eq!(wake.stirred.len(), 15);
    }

    #[test]
    fn a_bobber_makes_rings_until_there_is_a_fish() {
        let mut kit = Kit::default();
        kit.bobber.add(at(0), Vec3::X);
        for (time, phase) in [
            (1000, Phase::Casting),
            (2000, Phase::Waiting),
            (5000, Phase::Playing),
        ] {
            kit.phase.add(at(time), phase);
        }
        kit.bites.add(at(5000), true);
        kit.bites.add(at(6000), false);
        let kinds = [1500, 3000, 5500, 6500].map(|time| {
            lasting(&kit, at(time).since_epoch()).map(|(since, kind, _)| (since.as_millis(), kind))
        });
        let expected = [
            None,
            Some((2000, EffectKind::Waiting)),
            Some((5000, EffectKind::Biting)),
            None,
        ];
        assert_eq!(kinds, expected);
    }

    #[test]
    fn only_shoes_count_as_shoes() {
        assert!(has_shoes("hair=hair_3 feet=boots_1"));
        assert!(!has_shoes("hair=hair_3 feet=") && !has_shoes("top=feet"));
    }

    #[test]
    fn whoever_wades_into_the_water_does_not_splash() {
        assert!(!dives(vec3(200.0, 0.0, -50.0)));
        assert!(dives(vec3(0.0, 0.0, -150.0)) && dives(vec3(300.0, 300.0, 0.0)));
    }
}
