//! Knows what the animations of everyone followed when.

use std::sync::Arc;
use std::time::Duration;

use bevy::math::{Quat, Vec2, Vec3, Vec4};
use bevy::platform::collections::HashMap;
use lycan_recording::change::Changes;
use lycan_recording::gear::Gear;
use lycan_recording::motion::{Motion, RAGDOLL, Setting};
use lycan_recording::{MapId, PlayerId, Recording, UnixTime};

use super::gear::{Gears, Since};
use super::things::Things;

/// Is the value that says whether somebody wants to have their rod in the hand.
const HELD: &str = "item_held";
/// Is the signal that begins an action.
const ACTION: &str = "action";
/// Are on for as long as an action goes on.
const LASTING: [&str; 2] = ["action_loop", "action_loop_idle"];

/// Has what the animations of everyone followed, which older recordings don't know.
#[derive(Debug, Default)]
pub(crate) struct Motions {
    tracks: HashMap<Who, Track>,
    /// Has where animals, shells and swings were.
    pub(crate) things: Things,
    /// Has what they have for fishing.
    pub(crate) gear: Gears,
}

/// Is somebody with animations.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Who {
    Player(PlayerId),
    /// Is an animal or a part of fireworks with the name that [`Things`] has for it.
    Thing(Arc<str>),
}

impl From<PlayerId> for Who {
    fn from(player: PlayerId) -> Self {
        Who::Player(player)
    }
}

/// Has what the animations of someone followed, in the order of time.
#[derive(Debug, Default)]
struct Track {
    moves: Vec<(UnixTime, Motion)>,
    /// Has how far the body was tilted down and to its right since when, in degrees.
    tilts: Since<Vec2>,
    /// Says since when they are a ragdoll or not.
    falls: Since<bool>,
    /// Has how each limb of a ragdoll was turned in the world since when, by the name of its bone.
    limbs: HashMap<Arc<str>, Since<Vec4>>,
    /// Has where their hips were as a ragdoll since when.
    hips: Since<Vec3>,
    /// Has the last value of each name, which spares keeping the same one again.
    last: HashMap<Arc<str>, Setting>,
}

/// Is how somebody lies around as a ragdoll, in the world of the game with z up.
#[derive(Debug)]
pub(crate) struct Fallen<'a> {
    /// Is where their hips are, in inches.
    pub(crate) hips: Vec3,
    limbs: &'a HashMap<Arc<str>, Since<Vec4>>,
    at: Duration,
}

impl Fallen<'_> {
    /// Returns how the limb with a bone is turned, if it is one.
    pub(crate) fn turn(&self, bone: &str) -> Option<Quat> {
        let turn = self.limbs.get(bone)?.between(self.at)?;
        Some(Quat::from_vec4(turn.try_normalize()?))
    }
}

impl Motions {
    /// Reads what the changes of a recording say, and where its things were on a map.
    pub(super) fn read(changes: &Changes, things: &Recording, map: MapId) -> Self {
        let texts: Vec<Arc<str>> = changes.texts().iter().map(|text| (**text).into()).collect();
        let mut motions = Motions {
            things: Things::read(changes, &texts, things, map),
            ..Motions::default()
        };
        for index in 0..changes.len() {
            let (capture, changed) = changes.get(index);
            // Those of a player are next to each other.
            for changed in changed.chunk_by(|a, b| a.player() == b.player()) {
                let found = changed
                    .iter()
                    .filter_map(|change| Motion::read(change, &texts));
                let Some(player) = changed[0].player() else {
                    let mut animals: HashMap<_, Vec<_>> = HashMap::new();
                    for (animal, motion) in found.filter_map(Motion::split_thing) {
                        animals.entry(animal).or_default().push(motion);
                    }
                    for (animal, found) in animals {
                        motions.add(Who::Thing(animal), capture.time(), found);
                    }
                    continue;
                };
                motions.add(player, capture.time(), found.collect());
                for change in changed {
                    let gear = change.channel();
                    let gear = gear.and_then(|gear| Gear::read(gear, change.value(), &texts));
                    if let Some(gear) = gear {
                        motions.gear.add(player, capture.time(), gear);
                    }
                }
            }
        }
        motions
    }

    /// Adds what someone's animations follow at the time of a capture, which must not be earlier than the last one.
    pub(crate) fn add(&mut self, who: impl Into<Who>, time: UnixTime, motions: Vec<Motion>) {
        if motions.is_empty() {
            return;
        }
        let who = who.into();
        let track = self.tracks.entry(who.clone()).or_default();
        let ago = motions.iter().filter_map(|motion| match motion {
            Motion::Signal { ago, .. } => Some(*ago),
            _ => None,
        });
        // The game sets values together with the signal that needs them.
        let changed = time.before(ago.max().unwrap_or_default());
        let last = track.moves.last().map_or(changed, |(last, _)| *last);
        let mut signals = Vec::new();
        for motion in motions {
            match motion {
                Motion::Value { name, value } => {
                    if *name == *RAGDOLL {
                        track.falls.add(time, value != Setting::Number(0.0));
                        continue;
                    }
                    if track.last.get(&name) != Some(&value) {
                        if let Who::Player(player) = who
                            && *name == *HELD
                        {
                            let is_held = value != Setting::Number(0.0);
                            self.gear.hold(player, changed.max(last), is_held);
                        }
                        track.last.insert(Arc::clone(&name), value.clone());
                        let motion = Motion::Value { name, value };
                        track.moves.push((changed.max(last), motion));
                    }
                }
                Motion::Signal { ago, .. } => signals.push((time.before(ago).max(last), motion)),
                Motion::Tilt { pitch, roll } => {
                    let tilt = Vec2::new(pitch, roll);
                    track.tilts.add(time, tilt);
                }
                Motion::Limb { bone, turn } => {
                    let limb = track.limbs.entry(bone).or_default();
                    let turn = Vec4::from(turn);
                    // Both signs are the same rotation, and the nearer one makes the shorter way.
                    let last = limb.last().copied().unwrap_or(turn);
                    limb.add(time, if last.dot(turn) < 0.0 { -turn } else { turn });
                }
                Motion::Hips(place) => track.hips.add(time, place),
            }
        }
        signals.sort_by_key(|(time, _)| *time);
        track.moves.append(&mut signals);
    }

    /// Returns whether anything is known about someone.
    pub(crate) fn knows(&self, who: impl Into<Who>) -> bool {
        self.tracks.contains_key(&who.into())
    }

    /// Returns what changed after a time and up to another one.
    pub(crate) fn between(
        &self,
        who: impl Into<Who>,
        from: UnixTime,
        to: UnixTime,
    ) -> &[(UnixTime, Motion)] {
        let moves = self.moves(&who.into());
        let place = |time| moves.partition_point(|(at, _)| *at <= time);
        let end = place(to);
        &moves[place(from).min(end)..end]
    }

    /// Returns every value that someone had at a time, and the signal of an action that went on.
    pub(crate) fn at(&self, who: impl Into<Who>, time: UnixTime) -> Vec<Motion> {
        let moves = self.moves(&who.into());
        let end = moves.partition_point(|(at, _)| *at <= time);
        let mut values: HashMap<&str, &Motion> = HashMap::new();
        let mut action = None;
        for (_, motion) in &moves[..end] {
            match motion {
                Motion::Value { name, .. } => {
                    values.insert(name, motion);
                }
                Motion::Signal { name, .. } if **name == *ACTION => action = Some(motion),
                _ => {}
            }
        }
        let is_on = |name: &&str| {
            let on = Setting::Number(1.0);
            matches!(values.get(name), Some(Motion::Value { value, .. }) if *value == on)
        };
        let action = action.filter(|_| LASTING.iter().any(is_on));
        values.into_values().chain(action).cloned().collect()
    }

    /// Returns how far someone is tilted down and to their right at a time since 1970, in degrees.
    pub(crate) fn tilt(&self, player: PlayerId, time: Duration) -> Vec2 {
        let track = self.tracks.get(&Who::from(player));
        track
            .and_then(|track| track.tilts.between(time))
            .unwrap_or_default()
    }

    /// Returns how someone lies at a time since 1970, if they are a ragdoll then.
    pub(crate) fn fallen(&self, player: PlayerId, time: Duration) -> Option<Fallen<'_>> {
        let track = self.tracks.get(&Who::from(player))?;
        track.falls.at(time).filter(|(_, falls)| **falls)?;
        Some(Fallen {
            hips: track.hips.between(time)?,
            limbs: &track.limbs,
            at: time,
        })
    }

    fn moves(&self, who: &Who) -> &[(UnixTime, Motion)] {
        let track = self.tracks.get(who);
        track.map_or(&[], |track| &track.moves)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::f32::consts::FRAC_PI_2;

    use lycan_recording::change::{Change, Channel};
    use lycan_recording::format::Entry;
    use lycan_recording::samples::recording;
    use lycan_recording::{Captures, MapId, turn};

    use super::*;
    use crate::recording::live::samples::live;
    use crate::recording::{Opened, Outfits};

    pub(crate) fn value(name: &str, number: f32) -> Motion {
        Motion::Value {
            name: name.into(),
            value: Setting::Number(number),
        }
    }

    pub(crate) fn signal(name: &str, value: Option<&str>, ago: u64) -> Motion {
        Motion::Signal {
            name: name.into(),
            value: value.map(Arc::from),
            ago: Duration::from_millis(ago),
        }
    }

    fn time(millis: u64) -> UnixTime {
        UnixTime::from_millis(millis)
    }

    const YOU: PlayerId = PlayerId::YOU;

    #[test]
    fn what_changed_is_found_by_its_time() {
        let mut motions = Motions::default();
        let speed = |number| value("move_speed", number);
        motions.add(YOU, time(1000), vec![speed(0.0), value("wet", 1.0)]);
        motions.add(YOU, time(1050), vec![speed(0.0)]);
        let jump = signal("jump", None, 30);
        motions.add(YOU, time(1100), vec![jump.clone(), speed(200.0)]);

        let between = |from, to| {
            let found = motions.between(YOU, time(from), time(to));
            let found = found.iter().map(|(at, motion)| (*at, motion.clone()));
            found.collect::<Vec<_>>()
        };
        // The speed belongs to the jump, so both count from the same time.
        let both = [(time(1070), speed(200.0)), (time(1070), jump)];
        assert_eq!(between(1000, 1069), []);
        assert_eq!(between(1000, 1070), both);
        assert_eq!(between(1070, 9000), []);
        assert_eq!(between(9000, 1000), []);

        assert_eq!(motions.at(YOU, time(999)), []);
        let mut values = motions.at(YOU, time(1069));
        values.sort_by_key(|motion| format!("{motion:?}"));
        assert_eq!(values, [speed(0.0), value("wet", 1.0)]);
        assert!(motions.at(YOU, time(1070)).contains(&speed(200.0)));
        assert!(motions.knows(YOU) && !motions.knows(PlayerId::from(1)));
        assert_eq!(motions.at(PlayerId::from(1), time(9000)), []);
        assert_eq!(motions.between(PlayerId::from(1), time(0), time(9000)), []);
    }

    #[test]
    fn a_ragdoll_is_known_between_two_looks_and_only_while_it_lies() {
        let mut motions = Motions::default();
        let look = |falls: f32, yaw: f32, x: f32| {
            let turn = Quat::from_rotation_z(yaw);
            // The other sign is the same rotation.
            let turn = if x > 15.0 { -turn } else { turn };
            let limb = Motion::Limb {
                bone: "head".into(),
                turn,
            };
            vec![limb, Motion::Hips(Vec3::X * x), value(RAGDOLL, falls)]
        };
        motions.add(YOU, time(1000), look(1.0, 0.0, 10.0));
        motions.add(YOU, time(1050), look(1.0, 1.0, 20.0));
        motions.add(YOU, time(1100), vec![value(RAGDOLL, 0.0)]);
        let at = |millis| motions.fallen(YOU, Duration::from_millis(millis));
        let middle = at(1025).unwrap();
        assert!((middle.hips.x - 15.0).abs() < 1e-3);
        let turn = middle.turn("head").unwrap();
        assert!(turn.angle_between(Quat::from_rotation_z(0.5)) < 0.01);
        assert!(middle.turn("tail").is_none());
        assert!(at(999).is_none() && at(1100).is_none());
        assert_eq!(
            motions.at(YOU, time(1050)),
            [],
            "animations know nothing of it"
        );
    }

    #[test]
    fn an_action_that_goes_on_is_known_with_its_signal() {
        let mut motions = Motions::default();
        let clap = signal("action", Some("CLAP"), 0);
        let begin = vec![value("action_loop", 1.0), clap.clone()];
        motions.add(YOU, time(1000), begin);
        motions.add(YOU, time(2000), vec![value("action_loop", 0.0)]);
        assert!(motions.at(YOU, time(1999)).contains(&clap));
        assert!(!motions.at(YOU, time(2000)).contains(&clap));
    }

    #[test]
    fn a_body_tilts_smoothly_and_only_right_before_a_change() {
        let mut motions = Motions::default();
        for (at, pitch) in [(1000, 0.0), (1050, 0.0), (3000, 20.0)] {
            motions.add(YOU, time(at), vec![Motion::Tilt { pitch, roll: 0.0 }]);
        }
        for (at, pitch) in [
            (0, 0.0),
            (2900, 0.0),
            (2975, 10.0),
            (3000, 20.0),
            (9000, 20.0),
        ] {
            let tilt = motions.tilt(YOU, Duration::from_millis(at));
            assert!((tilt.x - pitch).abs() < 1e-3, "{tilt} at {at}");
        }
        assert_eq!(motions.tilt(1.into(), Duration::MAX), Vec2::ZERO);
    }

    #[test]
    fn a_body_tilts_evenly_in_a_slow_game() {
        let mut motions = Motions::default();
        for at in (1000..2000).step_by(100) {
            let pitch = at as f32 / 100.0;
            motions.add(YOU, time(at), vec![Motion::Tilt { pitch, roll: 0.0 }]);
        }
        for at in (1000..1900).step_by(10) {
            let tilt = motions.tilt(YOU, Duration::from_millis(at));
            assert!((tilt.x - at as f32 / 100.0).abs() < 1e-3, "{tilt} at {at}");
        }
    }

    #[test]
    fn the_running_game_adds_to_what_is_shown() {
        let game = live(&[]);
        let shared = Arc::clone(&game.motions);
        let captures = Arc::new(recording(&[(1000, 0, &[(0, Vec3::ZERO)])]));
        let opened = Opened::follow(captures, MapId::default(), game, Outfits::default()).unwrap();
        assert!(!opened.motions().knows(YOU));
        let wet = vec![value("wet", 1.0)];
        shared.lock().unwrap().add(YOU, time(1000), wet);
        assert!(opened.motions().knows(YOU));
    }

    #[test]
    fn motions_are_read_from_a_recording() {
        let mut texts = Vec::new();
        let mut line = |text: &str| {
            texts.push(text.to_owned());
            texts.len() as u32 - 1
        };
        let clap = signal("action", Some("CLAP"), 20);
        let mut slots = Vec::new();
        let duck = "duck 3f2a91c0";
        for (player, motion) in [
            (Some(0), value("wet", 1.0)),
            (Some(1), clap.clone()),
            (None, value("steer", 0.5).of_thing(duck)),
            (None, value("steer", 0.25).of_thing("duck 1")),
        ] {
            let (channel, numbers) = motion.write(&mut line);
            let player = player.map(PlayerId::from);
            slots.push(Entry::from(Change::new(player, channel, numbers)));
        }
        let lying = Quat::from_rotation_x(1.0);
        let name = line(duck);
        let [first, second] = turn::write(lying);
        let turned = Change::new(None, Channel::ThingTurn, [name, first, second]);
        slots.push(turned.into());
        let mut written = Captures::default();
        written.push(time(1000), MapId::default(), slots);
        let place = Entry::new(0.into(), Vec3::X, 90.0);
        let old = Entry::new(1.into(), Vec3::X, 90.0);
        let mut places = Captures::default();
        places.push(time(1000), MapId::default(), [place, old]);
        let names = vec![duck.to_owned(), "duck 1".to_owned()];
        let things = Recording::new(places, names, Vec::new());
        let changes = Changes::new(written, texts);
        let motions = Motions::read(&changes, &things, MapId::default());

        let all = |who| motions.between(who, time(0), time(9000));
        assert_eq!(all(YOU.into()), [(time(1000), value("wet", 1.0))]);
        assert_eq!(all(Who::Player(1.into())), [(time(980), clap)]);
        let steer = [(time(1000), value("steer", 0.5))];
        assert_eq!(all(Who::Thing(duck.into())), steer);

        // Where no turn was recorded, there is still the direction.
        for (name, turn) in [
            (duck, turn::upright(lying)),
            ("duck 1", Quat::from_rotation_y(FRAC_PI_2)),
        ] {
            let mut found = motions.things.at(time(1000).since_epoch());
            let found = found.find(|found| *found.name == *name).unwrap();
            assert!(found.turn.angle_between(turn) < 1e-3, "{name}");
        }
    }
}
