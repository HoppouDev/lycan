//! Lets characters move like in the game, by playing its animations up to the shown moment.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use bevy::prelude::*;
use lycan_map::{Actor, Animations, Bone, Event, Placed, Pose, STEPS, Species, Value};
use lycan_recording::motion::{EYES, FACE, HIPS, Motion, Setting};
use lycan_recording::{PlayerId, UnixTime};
use lycan_render::{Cast, Character, Gaze, Land, Rig};

use super::Figure;
use super::animals::chance;
use super::dandelions::Flights;
use super::things::Swings;
use super::wake::{on_map, turn_on_map};
use crate::playback::guess::{APART, Guess};
use crate::playback::{Playback, place};
use crate::recording::{Fallen, Motions, Opened};

/// Is how long before a moment it starts after a jump there, when most of what goes on has begun.
pub(super) const BEFORE: Duration = Duration::from_secs(8);
/// Is the most time that goes by in one step.
pub(super) const STEP: Duration = Duration::from_millis(100);
/// Is the time of the step in which something new begins, which is about a frame of the game.
const FIRST: Duration = Duration::from_millis(15);

/// Is the value that says who sits.
const SITTING: &str = "sitting";

/// Has the recorded values that say whether someone really sits.
///
/// The recorded one for sitting is also on while someone slides, but the animations would then change between both.
#[derive(Clone, Copy, Debug, Default)]
struct Seat {
    sits_or_slides: bool,
    slides: bool,
    /// Is on while they rest somewhere, such as on a swing.
    rests: bool,
}

impl Seat {
    /// Notes a recorded value, and returns whether it is one of these.
    fn note(&mut self, name: &str, value: &Setting) -> bool {
        let Setting::Number(number) = value else {
            return false;
        };
        let known = match name {
            SITTING => &mut self.sits_or_slides,
            "sliding" => &mut self.slides,
            "action_loop_idle" => &mut self.rests,
            _ => return false,
        };
        *known = *number != 0.0;
        true
    }

    fn sits(self) -> bool {
        self.sits_or_slides && (!self.slides || self.rests)
    }
}

/// Is what the character of a figure does.
#[derive(Component, Debug, Default)]
pub(crate) struct Act {
    actor: Actor,
    /// Is the time since 1970 up to which it was played, unless it has to start over.
    at: Option<Duration>,
    /// Is how they seem to move, if nothing else is known.
    guess: Option<Guess>,
    /// Says whether they fly with a dandelion, as far as that is a guess too.
    flies: bool,
    /// Says the same about sitting on a swing.
    swings_along: bool,
    seat: Seat,
    pose: Pose,
    /// Is the name of the face that they make, and empty for their own.
    face: Arc<str>,
    /// Is where their eyes look, apart from their small movements.
    eyes: Vec2,
    /// Is what happened in their animations in the last seconds, with the time since 1970.
    passed: VecDeque<(Duration, Event)>,
    /// Says whether something happened since the last step.
    has_news: bool,
    /// Says whether the pose is another one than in the last frame.
    pub(super) is_new: bool,
    /// Is how many steps swinging bones have to go on in this frame, unless they start over.
    pub(super) swings: Option<u32>,
}

/// Has everything that says how people move.
#[derive(Clone, Copy)]
struct Script<'a> {
    animations: &'a Animations,
    opened: &'a Opened,
    motions: &'a Motions,
    land: &'a Land,
    flights: &'a Flights,
    swings: &'a Swings,
}

impl Act {
    /// Plays everything that someone did up to a moment.
    fn go_to(&mut self, moment: Duration, player: PlayerId, script: Script) {
        let now = script.opened.begin.since_epoch() + moment;
        let start = now.saturating_sub(BEFORE);
        let is_known = script.motions.knows(player);
        let last = self.at.filter(|at| (start..=now).contains(at));
        let last = last.filter(|_| is_known != self.guess.is_some());
        self.swings = swung(last, now);
        if last == Some(now) {
            self.is_new = false;
            return;
        }
        let from = last.unwrap_or_else(|| {
            self.actor = Actor::new(script.animations);
            self.guess = (!is_known).then(Guess::default);
            self.flies = false;
            self.swings_along = false;
            self.face = Arc::default();
            self.eyes = Vec2::ZERO;
            self.seat = Seat::default();
            self.passed.clear();
            for motion in script.motions.at(player, time(start)) {
                self.apply(motion, script.animations);
            }
            start
        });
        self.at = Some(from);
        let moves = script.motions.between(player, time(from), time(now));
        for (at, motion) in moves {
            self.play(at.since_epoch(), player, script);
            self.apply(motion.clone(), script.animations);
        }
        self.play(now, player, script);
        self.pose = self.actor.pose(script.animations);
        self.is_new = true;
    }

    /// Notes something that happened at a time since 1970, and forgets what is long over.
    pub(super) fn note(&mut self, at: Duration, event: Event) {
        let start = at.saturating_sub(BEFORE);
        while self.passed.front().is_some_and(|(at, _)| *at < start) {
            self.passed.pop_front();
        }
        self.passed.push_back((at, event));
    }

    /// Returns the last event with one of these names, and how long before a time since 1970 it was.
    pub(super) fn last(&self, names: &[&str], now: Duration) -> Option<(Duration, &Event)> {
        let mut events = self.passed.iter().rev();
        let (at, event) = events.find(|(_, event)| names.contains(&&*event.name))?;
        Some((now.checked_sub(*at)?, event))
    }

    /// Returns the last event with one of these names, unless it was longer ago than something else.
    pub(super) fn last_within(
        &self,
        names: &[&str],
        now: Duration,
        since: Duration,
    ) -> Option<(Duration, &Event)> {
        self.last(names, now).filter(|(ago, _)| *ago <= since)
    }

    /// Returns what happened after a time since 1970 until another one.
    pub(super) fn between(
        &self,
        from: Duration,
        to: Duration,
    ) -> impl Iterator<Item = (Duration, &Event)> {
        let events = self.passed.iter().map(|(at, event)| (*at, event));
        events.filter(move |(at, _)| from < *at && *at <= to)
    }

    /// Goes on up to a time since 1970, while nothing new is known.
    fn play(&mut self, to: Duration, player: PlayerId, script: Script) {
        let mut at = self.at.unwrap_or(to);
        while at < to {
            // An animation only starts at the end of the step that lets it begin.
            let most = if std::mem::take(&mut self.has_news) {
                FIRST
            } else {
                STEP
            };
            let next = to.min(at + most);
            self.guess(next, player, script);
            let seconds = (next - at).as_secs_f32();
            for event in self.actor.step(script.animations, seconds) {
                self.note(next, event);
            }
            at = next;
        }
        self.at = Some(at);
    }

    /// Guesses how someone goes on from where they are, if nothing else is known.
    fn guess(&mut self, at: Duration, player: PlayerId, script: Script) {
        let Some(guess) = &mut self.guess else {
            return;
        };
        let moment = at.saturating_sub(script.opened.begin.since_epoch());
        let find = |moment| place(script.opened, moment, player);
        let Some(now) = find(moment) else {
            return;
        };
        let around = [moment.saturating_sub(APART), moment + APART];
        let [before, after] = around.map(|moment| find(moment).unwrap_or(now));
        let swings = script.swings.is_used(moment, find);
        *guess = match swings {
            true => Guess::default(),
            false => guess.next([before, now, after], script.land.water(now)),
        };
        for (name, number) in guess.values() {
            self.actor
                .set(script.animations, name, Value::Number(number));
        }
        for name in guess.signals() {
            self.actor
                .signal(script.animations, name, Value::Flag(true));
        }
        let flies = script.flights.flies(player, at);
        if std::mem::replace(&mut self.flies, flies) != flies {
            let lasts = Value::Number(f32::from(u8::from(flies)));
            self.actor.set(script.animations, "action_loop", lasts);
            if flies {
                let action = Value::Name("DANDELION".into());
                self.actor.signal(script.animations, "action", action);
            }
        }
        if std::mem::replace(&mut self.swings_along, swings) != swings {
            let lasts = Value::Flag(swings);
            self.actor.set(script.animations, "action_loop_idle", lasts);
            if swings {
                let action = Value::Name("SWING".into());
                self.actor.signal(script.animations, "action", action);
            }
        }
    }

    /// Gives something that the game said to the animations.
    fn apply(&mut self, motion: Motion, animations: &Animations) {
        self.has_news = true;
        match motion {
            Motion::Value {
                name,
                value: Setting::Text(face),
            } if *name == *FACE => self.face = face,
            Motion::Value {
                name,
                value: Setting::Number(place),
            } if EYES.contains(&&*name) => self.eyes[usize::from(*name == *EYES[1])] = place,
            Motion::Value { name, value } => {
                if self.seat.note(&name, &value) {
                    let sits = Value::Flag(self.seat.sits());
                    self.actor.set(animations, SITTING, sits);
                }
                if *name == *SITTING {
                    return;
                }
                self.actor.set(animations, &name, self::value(value));
            }
            Motion::Signal { name, value, .. } => {
                let value = value.map_or(Value::Flag(true), Value::Name);
                self.actor.signal(animations, &name, value);
            }
            // The whole figure tilts instead.
            Motion::Tilt { .. } | Motion::Limb { .. } | Motion::Hips(_) => {}
        }
    }
}

/// Returns where the eyes of somebody glance at a time since 1970, as they always do a little.
fn glance(player: PlayerId, at: Duration) -> Vec2 {
    /// Is how many seconds they stay on average.
    const STAY: f64 = 1.2;
    const MOST: Vec2 = vec2(0.0075, 0.005);
    let turns = at.as_secs_f64() / STAY;
    let turn = turns as u64;
    let is_over = turns.fract() < f64::from(chance((player, turn)));
    let turn = turn.saturating_sub(is_over.into());
    let [x, y] = ["x", "y"].map(|way| chance((player, way, turn)) * 2.0 - 1.0);
    vec2(x, y) * MOST
}

/// Returns a recorded value as animations know it.
pub(super) fn value(setting: Setting) -> Value {
    match setting {
        Setting::Number(number) => Value::Number(number),
        Setting::Text(text) => Value::Name(text),
        Setting::Way { pitch, yaw } => {
            let [pitch, yaw] = [pitch, yaw].map(|angle| f32::from(angle).to_radians());
            Value::Way(Quat::from_euler(EulerRot::ZYX, yaw, pitch, 0.0) * Vec3::X)
        }
    }
}

/// Lays the bones of a pose down as a ragdoll has them, seen from a figure on the map.
///
/// All bones that are no limbs keep their place on the one that they hang on.
fn lay(pose: &mut [Placed], body: &[Bone], figure: Placed, fallen: &Fallen) {
    let mut whole: Vec<Placed> = Vec::with_capacity(pose.len());
    for (own, bone) in pose.iter_mut().zip(body) {
        let above = bone.parent.map_or(figure, |parent| whole[parent]);
        let back = above.turn.inverse();
        if let Some(turn) = fallen.turn(&bone.name) {
            own.turn = back * turn;
        }
        if bone.name == HIPS {
            own.place = back * (fallen.hips - above.place);
        }
        whole.push(Placed {
            place: above.place + above.turn * own.place,
            turn: above.turn * own.turn,
        });
    }
}

/// Returns how many steps swinging bones go on between two times since 1970, unless they start over.
pub(super) fn swung(last: Option<Duration>, now: Duration) -> Option<u32> {
    // Both have to be counted from the same start, so that no step gets lost.
    let steps = |at: Duration| at.as_millis() * u128::from(STEPS) / 1000;
    u32::try_from(steps(now).checked_sub(steps(last?))?).ok()
}

/// Puts the bones of a character where a pose has them.
pub(super) fn put(pose: &Pose, rig: &Rig, bones: &mut Query<&mut Transform>) {
    for (bone, placed) in rig.bones.iter().zip(&pose.bones) {
        if let Ok(mut bone) = bones.get_mut(*bone) {
            *bone = Transform::from_translation(placed.place).with_rotation(placed.turn);
        }
    }
}

/// Returns a time since 1970 in whole milliseconds, as recordings have it.
pub(super) fn time(since_epoch: Duration) -> UnixTime {
    UnixTime::default() + since_epoch
}

/// Puts the bones of everyone where they are at the shown moment.
pub(crate) fn act(
    playback: Res<Playback>,
    opened: Option<Res<Opened>>,
    (cast, land, flights, swings): (Res<Cast>, Res<Land>, Res<Flights>, Res<Swings>),
    mut figures: Query<(
        Entity,
        &Figure,
        Ref<Rig>,
        &mut Act,
        &mut Character,
        &mut Gaze,
    )>,
    mut bones: Query<&mut Transform>,
) {
    let (Some(opened), Some(animations)) = (opened, cast.animations(Species::Mouse)) else {
        return;
    };
    let motions = opened.motions();
    let script = Script {
        animations,
        opened: &opened,
        motions: &motions,
        land: &land,
        flights: &flights,
        swings: &swings,
    };
    figures
        .par_iter_mut()
        .for_each(|(_, figure, rig, mut act, ..)| {
            if rig.is_added() {
                // These may be other animations than before.
                *act = Act::default();
            }
            act.go_to(playback.moment, figure.0, script);
        });
    let now = opened.begin.since_epoch() + playback.moment;
    for (entity, figure, rig, act, mut character, mut gaze) in &mut figures {
        if !act.is_new {
            continue;
        }
        gaze.set_if_neq(Gaze(act.eyes + glance(figure.0, now)));
        // A change would show the face again.
        if character.face != *act.face {
            (*act.face).clone_into(&mut character.face);
        }
        let fallen = motions.fallen(figure.0, now);
        let body = cast.body(Species::Mouse).zip(bones.get(entity).ok());
        let Some((fallen, (body, stand))) = fallen.zip(body) else {
            put(&act.pose, &rig, &mut bones);
            continue;
        };
        let stand = Placed {
            place: on_map(stand.translation),
            turn: turn_on_map(stand.rotation),
        };
        let mut pose = act.pose.clone();
        lay(&mut pose.bones, &body.bones, stand, &fallen);
        put(&pose, &rig, &mut bones);
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use lycan_recording::MapId;
    use lycan_recording::motion::RAGDOLL;
    use lycan_recording::samples::recording;

    use super::*;
    use crate::recording::motions::tests::{signal, value};

    /// Is when the recording starts, in milliseconds.
    const BEGIN: u64 = 1_000_000;

    fn animations() -> Animations {
        Animations::sample(&[Bone {
            name: "hand".to_owned(),
            parent: None,
            place: Vec3::X,
            turn: Quat::IDENTITY,
        }])
    }

    /// Returns a minute of someone who runs after 30 seconds.
    fn open() -> Opened {
        let place = |i: u64| [(0, Vec3::X * i.saturating_sub(300) as f32 * 0.5)];
        let places: Vec<_> = (0..600).map(place).collect();
        let captures = (0..).zip(&places);
        let captures: Vec<_> = captures
            .map(|(i, place)| (BEGIN + i * 100, 0, &place[..]))
            .collect();
        let recording = Arc::new(recording(&captures));
        Opened::new(PathBuf::new(), recording, MapId::default()).unwrap()
    }

    /// Goes to each moment in milliseconds, and returns by how many degrees the hand is turned there.
    fn turns(act: &mut Act, motions: &Motions, moments: impl IntoIterator<Item = u64>) -> Vec<f32> {
        let (animations, opened, land) = (animations(), open(), Land::default());
        let flights = Flights::default();
        let script = Script {
            animations: &animations,
            opened: &opened,
            motions,
            land: &land,
            flights: &flights,
            swings: &Swings::default(),
        };
        let turn = |moment| {
            act.go_to(Duration::from_millis(moment), PlayerId::YOU, script);
            let (yaw, ..) = act.pose.bones[0].turn.to_euler(EulerRot::ZYX);
            yaw.to_degrees()
        };
        moments.into_iter().map(turn).collect()
    }

    /// Returns motions of someone who waves at a moment in milliseconds.
    fn waving(moment: u64) -> Motions {
        let mut motions = Motions::default();
        let time = UnixTime::from_millis(BEGIN + moment);
        let wave = vec![value("action_loop", 1.0), signal("action", Some("WAVE"), 0)];
        motions.add(PlayerId::YOU, time, wave);
        motions
    }

    #[track_caller]
    fn assert_near(found: &[f32], expected: &[f32]) {
        let mut pairs = found.iter().zip(expected);
        let is_near = pairs.all(|(a, b)| (a - b).abs() < 1.5);
        assert!(is_near, "{found:?} is not {expected:?}");
    }

    #[test]
    fn bones_follow_an_animation_from_its_signal_on() {
        let motions = waving(5000);
        let moments = [4990, 5000, 5500, 5500, 6000, 9000];
        let found = turns(&mut Act::default(), &motions, moments);
        assert_near(&found, &[0.0, 0.0, 45.0, 45.0, 90.0, 90.0]);
    }

    #[test]
    fn a_jump_shows_the_same_as_playing_up_to_there() {
        let motions = waving(5000);
        let mut act = Act::default();
        let played = turns(&mut act, &motions, (0..=5730).step_by(33));
        let back = turns(&mut act, &motions, [9000, 5709]);
        assert_near(&[back[1]], &[played[173]]);
        assert_near(&[back[1]], &[0.709 * 90.0]);
    }

    #[test]
    fn whoever_slides_does_not_sit() {
        let mut seat = Seat::default();
        let mut sits = |name, number| {
            assert!(seat.note(name, &Setting::Number(number)));
            seat.sits()
        };
        assert!(!sits("sliding", 1.0));
        assert!(!sits("sitting", 1.0));
        assert!(sits("action_loop_idle", 1.0));
        assert!(!sits("action_loop_idle", 0.0));
        assert!(sits("sliding", 0.0));
        assert!(!sits("sitting", 0.0));
        assert!(!seat.note("on_ground", &Setting::Number(1.0)));
    }

    #[test]
    fn a_face_stays_until_there_is_another_one() {
        let mut motions = Motions::default();
        for (moment, name) in [(5000, "smug"), (6000, "")] {
            let face = Motion::Value {
                name: FACE.into(),
                value: Setting::Text(name.into()),
            };
            let time = UnixTime::from_millis(BEGIN + moment);
            motions.add(PlayerId::YOU, time, vec![face]);
        }
        let mut act = Act::default();
        for (moment, face) in [(4000, ""), (5500, "smug"), (7000, ""), (5500, "smug")] {
            turns(&mut act, &motions, [moment]);
            assert_eq!(&*act.face, face, "at {moment}");
        }
    }

    #[test]
    fn an_action_goes_on_that_began_long_before() {
        let found = turns(&mut Act::default(), &waving(5000), [50_000]);
        assert_near(&found, &[90.0]);
    }

    #[test]
    fn places_tell_who_runs_if_nothing_else_does() {
        let mut act = Act::default();
        let speed = |act: &mut Act, moment| {
            turns(act, &Motions::default(), [moment]);
            act.guess.unwrap().values()[0].1
        };
        assert_eq!(speed(&mut act, 20_000), 0.0);
        let running = speed(&mut act, 40_000);
        assert!((running - 196.9).abs() < 1.0, "{running}");
        // Once more is known, guesses must not get in the way.
        turns(&mut act, &waving(5000), [40_010]);
        assert!(act.guess.is_none());
    }
    #[test]
    fn a_ragdoll_lies_where_it_was_recorded_whatever_its_figure_does() {
        let bone = |name: &str, parent, place| Bone {
            name: name.to_owned(),
            parent,
            place,
            turn: Quat::IDENTITY,
        };
        let body = [
            bone("root", None, Vec3::ZERO),
            bone(HIPS, Some(0), Vec3::Z * 30.0),
            bone("spine", Some(1), Vec3::Z * 10.0),
            bone("head", Some(2), Vec3::Z * 10.0),
        ];
        let turn = Quat::from_rotation_y(1.5);
        let limbs = [(HIPS, turn), ("head", Quat::from_rotation_x(0.7))];
        let mut motions = Motions::default();
        let mut found = vec![Motion::Hips(vec3(100.0, 50.0, 5.0)), value(RAGDOLL, 1.0)];
        found.extend(limbs.map(|(bone, turn)| Motion::Limb {
            bone: bone.into(),
            turn,
        }));
        motions.add(PlayerId::YOU, UnixTime::from_millis(BEGIN), found);
        let fallen = motions.fallen(PlayerId::YOU, Duration::from_millis(BEGIN));
        for stand in [Vec3::ZERO, vec3(90.0, 40.0, -7.0)] {
            let figure = Placed {
                place: stand,
                turn: Quat::from_rotation_z(stand.x),
            };
            let mut pose = body.each_ref().map(|bone| Placed {
                place: bone.place,
                turn: bone.turn,
            });
            lay(&mut pose, &body, figure, fallen.as_ref().unwrap());
            let mut at = figure;
            let mut places = Vec::new();
            for own in pose {
                at = Placed {
                    place: at.place + at.turn * own.place,
                    turn: at.turn * own.turn,
                };
                places.push(at);
            }
            assert!(places[1].place.distance(vec3(100.0, 50.0, 5.0)) < 1e-3);
            assert!(places[1].turn.angle_between(turn) < 1e-2);
            // The spine is no limb, so it goes along with the hips.
            let spine = vec3(100.0, 50.0, 5.0) + turn * Vec3::Z * 10.0;
            assert!(places[2].place.distance(spine) < 1e-3);
            assert!(places[3].turn.angle_between(limbs[1].1) < 1e-2);
        }
    }

    #[test]
    fn eyes_jump_a_little_but_are_the_same_at_the_same_moment() {
        let places: Vec<Vec2> = (0..1200)
            .map(|step| glance(PlayerId::YOU, Duration::from_millis(1_000_000 + step * 50)))
            .collect();
        assert!(
            places
                .iter()
                .all(|place| place.abs().cmple(vec2(0.0075, 0.005)).all())
        );
        let jumps = places.windows(2).filter(|pair| pair[0] != pair[1]).count();
        assert!((35..=65).contains(&jumps), "{jumps} jumps in a minute");
        let again = glance(PlayerId::YOU, Duration::from_millis(1_005_000));
        assert_eq!(again, places[100]);
    }

    #[test]
    fn recorded_eyes_look_to_the_side() {
        let animations = animations();
        let mut act = Act::default();
        for (name, place) in EYES.iter().zip([0.2, -0.1]) {
            let value = Setting::Number(place);
            let name = (*name).into();
            act.apply(Motion::Value { name, value }, &animations);
        }
        assert_eq!(act.eyes, vec2(0.2, -0.1));
    }
}
