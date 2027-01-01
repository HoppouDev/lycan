//! Reads what the animations of everyone follow.
//!
//! The game gives each model values, which stay, and signals, which are gone after the next frame.

use std::collections::{HashMap, HashSet};
use std::mem;
use std::sync::Arc;
use std::time::{Duration, Instant};

use lycan_recording::change::Channel;
use lycan_recording::motion::{EYES, FACE, Motion, Setting};
use mat::{Addr, Memory, Ptr64};

use super::calls::LOST;
use super::fireworks::{PLACES, holds_launcher};
use super::hooked::Source;
use super::talk::GESTURES;
use super::{Facts, Look, stored};
use crate::error::Result;
use crate::game::{entries, find, text};
use crate::objects::Object;
use crate::ring::{ACTION, DIRECTION, Event, PRESSED};
use crate::types::animation::{AnimationEntry, SignalEntry};
use crate::types::dictionary::{Dictionary, DictionaryEntry};
use crate::types::guid::Guid;
use crate::types::hash_set::HashSetEx;

/// Has the names of the choices behind the numbers that others send.
const CHOICES: &str = "[package.pom.mouse_fishing!Sandbox.PlayerAnimGraph.IdOptions]";
/// Leads to everything that runs once for the whole scene.
const SYSTEMS: &str = "[package.pom.mouse_fishing!Sandbox.Movement.MousePlayer.localInstance.GameObject.Scene.systems]";
/// Is the class of what ends the signals again.
const RESETS: &str = "package.pom.mouse_fishing!Sandbox.PlayerAnimGraphResetSystem";

/// Is where an array has its length.
const LENGTH: u64 = 8;

/// Are on while an action goes on that began with its signal.
const LASTING: [&str; 2] = ["action_loop", "action_loop_idle"];
/// Are signals, whose stored values say nothing.
const SIGNALS: [&str; 7] = [
    ACTION,
    "action_input_1",
    "do_item_action",
    "emote",
    "fish_input_pressed",
    "jump",
    "land",
];
/// Are values of an older kind of animations, which the current one does not use.
const UNUSED: [&str; 4] = ["action_selling", "emote_id", "fish_additive", "is_seated"];
/// Starts the values that move hands to others, which the current animations do not use either.
const HANDS: &str = "hand_ik";

/// Is the direction to where someone looks, for which the game stores something else.
const LOOK: &str = "look_target";
/// Is a speed in inches per second, while most other numbers are shares.
const SPEED: &str = "move_speed";

/// Is how exact most numbers are, because finer ones tremble all the time.
pub(super) const FINE: f32 = 0.02;
/// Is how exact the places of eyes are, which move by 0.2 at most.
const TINY: f32 = 0.005;
/// Is how exact angles are.
const COARSE: f32 = 1.0;
/// Is how exact speeds are, whose smaller changes can't be seen.
const ROUGH: f32 = 5.0;

/// Is for how long an action has to be gone until the same one is a new one.
///
/// Some actions are sent again with each frame while they last.
const PAUSE: Duration = Duration::from_millis(200);

/// Follows what the animations of everyone get.
#[derive(Debug)]
pub(super) struct Motions {
    choices: HashMap<String, Vec<Arc<str>>>,
    /// Is where the signals are, once it was found.
    signals: Option<Ptr64<Dictionary>>,
    /// Is the version of the signals that were read last.
    version: i32,
    /// Has the signals as they were last.
    known: Vec<SignalEntry>,
    /// Has the last action of each model, and when it was last there.
    actions: HashMap<Guid, (Arc<str>, Instant)>,
    /// Has where the next note of each model goes, which only hooks tell.
    directions: HashMap<Guid, String>,
    /// Has the ids of everyone who was there last time.
    present: HashSet<Guid>,
    /// Has the signals that no capture has yet.
    new: Vec<Signal>,
    /// Tells how the last look at the signals went.
    result: Result<()>,
}

/// Is a signal that a model got.
#[derive(Debug)]
struct Signal {
    /// Is the id of the model.
    model: Guid,
    name: Arc<str>,
    value: Option<Arc<str>>,
    at: Instant,
    /// Is the note or gesture that hooks saw with it, and what that is in the choices of the game.
    fact: Option<(Channel, Option<Arc<str>>)>,
}

impl From<Signal> for Motion {
    fn from(signal: Signal) -> Self {
        Motion::Signal {
            name: signal.name,
            value: signal.value,
            ago: signal.at.elapsed(),
        }
    }
}

impl Default for Motions {
    fn default() -> Self {
        Motions {
            choices: HashMap::new(),
            signals: None,
            version: 0,
            known: Vec::new(),
            actions: HashMap::new(),
            directions: HashMap::new(),
            present: HashSet::new(),
            new: Vec::new(),
            result: Ok(()),
        }
    }
}

impl Motions {
    /// Notices the signals since the last time, with a single small read when there are none.
    pub(super) fn listen(&mut self, look: &Look) {
        if let Err(e) = self.notice(look) {
            self.result = Err(e);
        }
    }

    fn notice(&mut self, look: &Look) -> Result<()> {
        let Some(at) = self.signals else {
            return Ok(());
        };
        let list: Dictionary = look.sbox.read(at)?;
        if list.version == self.version || list.entries.is_null() {
            return Ok(());
        }
        let mut signals: Vec<SignalEntry> = look.items(list.entries, list.count)?;
        signals.retain(|signal| signal.next >= -1 && !signal.model.is_null());
        self.note_new(signals, |motions, signal| motions.add(look, signal))?;
        self.version = list.version;
        Ok(())
    }

    /// Calls `add` for each signal that was not there the last time, until one can't be read.
    fn note_new(
        &mut self,
        signals: Vec<SignalEntry>,
        mut add: impl FnMut(&mut Self, &SignalEntry) -> Result<()>,
    ) -> Result<()> {
        for signal in &signals {
            // One that is not gone yet was already noticed.
            if !self.known.contains(signal) {
                add(self, signal)?;
                // The next look tries the others again, but not this one.
                self.known.push(*signal);
            }
        }
        self.known = signals;
        Ok(())
    }

    fn add(&mut self, look: &Look, signal: &SignalEntry) -> Result<()> {
        let at = Instant::now();
        let model = look.read(signal.model)?;
        let id: Guid = model.get("_id._a")?;
        let name = text(look.sbox, signal.name.into())?;
        let mut value = None;
        if name == ACTION {
            let [action] = stored::read(look, &model, [ACTION])?;
            value = action.and_then(|action| self.choice(ACTION, action));
            let Some(action) = &value else {
                return Ok(());
            };
            if !self.is_new(id, action, at) {
                return Ok(());
            }
        }
        self.new.push(Signal {
            model: id,
            name: name.into(),
            value,
            at,
            fact: None,
        });
        Ok(())
    }

    /// Notices a signal that the hooks saw.
    pub(super) fn hear(&mut self, signal: &Event) {
        let (name, value) = match signal.text.split_once(' ') {
            Some((name, value)) => (name, Some(value)),
            None => (signal.text.as_str(), None),
        };
        let model = Guid(signal.id);
        let value: Option<Arc<str>> = match (name, value) {
            (DIRECTION, Some(direction)) => {
                self.directions.insert(model, direction.to_owned());
                return;
            }
            (_, value) => value.map(Arc::from),
        };
        let fact = match &value {
            Some(action) if !self.is_new(model, action, signal.at) => return,
            Some(action) => Some((Channel::Gesture, Some(Arc::clone(action)))),
            None if name == PRESSED => {
                let direction = self.directions.get(&model).map(|text| text.as_str().into());
                Some((Channel::Note, direction))
            }
            None => None,
        };
        self.new.push(Signal {
            model,
            name: name.into(),
            value,
            at: signal.at,
            fact,
        });
    }

    /// Returns whether a model did something else before, or this one some time ago.
    fn is_new(&mut self, model: Guid, action: &Arc<str>, at: Instant) -> bool {
        let before = self.actions.insert(model, (Arc::clone(action), at));
        before.is_none_or(|(last, seen)| {
            last != *action || at.saturating_duration_since(seen) >= PAUSE
        })
    }

    /// Returns which choice a text is.
    fn number(&self, name: &str, choice: &str) -> Option<i32> {
        let place = self
            .choices
            .get(name)?
            .iter()
            .position(|one| **one == *choice)?;
        i32::try_from(place).ok()
    }

    /// Adds the note or the gesture that a signal stands for.
    fn add_fact(&self, player: usize, signal: &Signal, facts: &mut Facts) {
        let Some((channel, choice)) = &signal.fact else {
            return;
        };
        let number = |name| self.number(name, choice.as_deref()?);
        if *channel == Channel::Note {
            let ago = signal.at.elapsed().as_millis() as u32;
            let direction = number(DIRECTION).unwrap_or(LOST);
            facts.add(Some(player), *channel, [ago.into(), direction.into()]);
        } else if let Some(gesture) = number(ACTION).filter(|action| GESTURES.contains(action)) {
            facts.add(Some(player), *channel, [gesture.into()]);
        }
    }

    /// Returns what a number stands for, if it is a choice.
    fn choice(&self, name: &str, number: i32) -> Option<Arc<str>> {
        let choices = self.choices.get(name)?;
        choices.get(usize::try_from(number).ok()?).cloned()
    }

    /// Adds the values of everyone as they are now, and the signals since the last time.
    pub(super) fn read(&mut self, look: &Look, facts: &mut Facts, source: Source) -> Result<()> {
        if self.choices.is_empty() {
            self.choices = choices(look)?;
        }
        if source == Source::Traces {
            // The garbage collector can move the signals at any time.
            self.signals = Some(signals(look)?);
        }
        let mut models = Vec::new();
        let (mut everyone, mut read) = (HashSet::new(), HashSet::new());
        let result = look.each(|player, mouse| {
            let id: Guid = mouse.get("_id._a")?;
            everyone.insert(id);
            let animation = look.follow(mouse, "PlayerAnimationController")?;
            let model = look.follow(&animation, "PlayerModel")?;
            models.push((model.get::<Guid>("_id._a")?, player));
            let values = self.values(look, mouse, &animation, &model)?;
            let values = values.into_iter().map(|(name, value)| Motion::Value {
                name: name.into(),
                value,
            });
            facts.motions.extend(values.map(|motion| (player, motion)));
            let [pitch, roll] = look.samples[player].tilt;
            facts.motions.push((player, Motion::Tilt { pitch, roll }));
            if !self.present.contains(&id)
                && let Some(value) = self.lasting(look, &model)?
            {
                let signal = Motion::Signal {
                    name: ACTION.into(),
                    value: Some(value),
                    ago: Duration::ZERO,
                };
                facts.motions.push((player, signal));
            }
            read.insert(id);
            Ok(())
        });
        for signal in mem::take(&mut self.new) {
            let player = models.iter().find(|(model, _)| *model == signal.model);
            if let Some((_, player)) = player {
                // It goes on for as long as they place a launcher, which is known already.
                if *signal.name == *PLACES && holds_launcher(facts, *player) {
                    continue;
                }
                self.add_fact(*player, &signal, facts);
                facts.motions.push((*player, signal.into()));
            } else if let Some(thing) = facts
                .things
                .iter_mut()
                .find(|thing| thing.model == Some(signal.model))
            {
                thing.motions.push(signal.into());
            }
            // Whoever left has no model any more.
        }
        self.meet(&everyone, read);
        self.actions.retain(|_, (_, seen)| seen.elapsed() < PAUSE);
        mem::replace(&mut self.result, Ok(())).and(result)
    }

    /// Notes who is there, of whom some could not be read this time.
    fn meet(&mut self, everyone: &HashSet<Guid>, read: HashSet<Guid>) {
        // Whoever was there before is not new only because of that.
        self.present.retain(|id| everyone.contains(id));
        self.present.extend(read);
    }

    /// Returns the action that a model is in the middle of, whose signal is long gone.
    fn lasting(&self, look: &Look, model: &Object) -> Result<Option<Arc<str>>> {
        let [first, second] = LASTING;
        let [action, first, second] = stored::read(look, model, [ACTION, first, second])?;
        let lasts = [first, second]
            .into_iter()
            .flatten()
            .any(|is_on| is_on != 0);
        let action = action.filter(|_| lasts);
        Ok(action.and_then(|action| self.choice(ACTION, action)))
    }

    /// Returns what the animations of a player follow until it changes.
    fn values(
        &self,
        look: &Look,
        mouse: &Object,
        animation: &Object,
        model: &Object,
    ) -> Result<Vec<(String, Setting)>> {
        let mut values = Vec::new();
        for (name, entry) in stored::entries(look, model)? {
            // One that was moved meanwhile is there again next time.
            let Some(name) = name.text().filter(|name| is_used(name)) else {
                continue;
            };
            if let Some(value) = self.value(look, mouse, &name, &entry)? {
                values.push((name, value));
            }
        }
        // The game keeps these only where this program can't find them by their names.
        let pose: i32 = animation.get("PhotoCameraPose")?;
        let show = look.follow(mouse, "ShowOffController")?;
        let size = i32::from(show.get::<i32>("ShowingOff.HoldAnimation")? == 1);
        let is = |is_so: bool| Setting::Number(f32::from(u8::from(is_so)));
        for (name, value) in [
            ("action_camera", Some(is(pose != 0))),
            ("action_camera_self", Some(is(pose == 2))),
            ("showing_off", Some(is(show.is("ShowingOff.ShowingOff")?))),
            (
                "show_off_type",
                self.choice("show_off_type", size).map(Setting::Text),
            ),
        ] {
            values.extend(value.map(|value| (name.to_owned(), value)));
        }
        for (name, field, step) in [
            ("aim_camera_pitch", "PhotoAimPitch", COARSE),
            ("aim_camera_yaw", "PhotoAimYaw", COARSE),
            ("aim_camera_weight", "PhotoAimWeight", FINE),
            ("aim_camera_arm_pitch", "PhotoArmPitch", COARSE),
            ("aim_camera_arm_yaw", "PhotoArmYaw", COARSE),
            ("aim_camera_arm_weight", "PhotoArmWeight", FINE),
        ] {
            let number = rounded(animation.get(field)?, step);
            values.push((name.to_owned(), Setting::Number(number)));
        }
        let face = look.follow(mouse, "FaceAnimationController")?;
        let eyes: [f32; 2] = face.get("_eyeLookOffset._vec.X")?;
        let weight = face.get("_eyeLookWeight")?;
        for (name, number) in EYES.iter().zip(gaze(eyes, weight)) {
            values.push(((*name).to_owned(), Setting::Number(number)));
        }
        let face: Ptr64 = face.get("_faceOverride")?;
        let face = match face.is_null() {
            true => String::new(),
            false => look.text(&look.read(face)?, "ResourceName")?,
        };
        values.push((FACE.to_owned(), Setting::Text(face.into())));
        Ok(values)
    }

    /// Returns a stored value as the animations get it, unless a choice is unknown.
    fn value(
        &self,
        look: &Look,
        mouse: &Object,
        name: &str,
        entry: &AnimationEntry,
    ) -> Result<Option<Setting>> {
        if name == LOOK {
            let [pitch, yaw]: [f32; 2] =
                look.follow(mouse, "LookHandler")?.get("_lookSent.pitch")?;
            let [pitch, yaw] = [pitch, yaw].map(|angle| angle.round() as i16);
            return Ok(Some(Setting::Way { pitch, yaw }));
        }
        if self.choices.contains_key(name) {
            return Ok(self.choice(name, entry.integer()).map(Setting::Text));
        }
        let step = if name == SPEED { ROUGH } else { FINE };
        Ok(Some(Setting::Number(rounded(entry.number(), step))))
    }
}

/// Returns where eyes look that have gone a share of the way to somebody, which starts and ends slowly.
///
/// The small movements that they always make are others at each computer, so they are left out.
fn gaze(eyes: [f32; 2], weight: f32) -> [f32; 2] {
    let share = weight * weight * (3.0 - 2.0 * weight);
    eyes.map(|place| rounded(place * share, TINY))
}

/// Returns whether a stored value moves anything until it changes.
fn is_used(name: &str) -> bool {
    !SIGNALS.contains(&name) && !UNUSED.contains(&name) && !name.starts_with(HANDS)
}

/// Returns a number in whole steps, or 0 for one that is none.
pub(super) fn rounded(number: f32, step: f32) -> f32 {
    match number.is_finite() {
        true => (number / step).round() * step,
        false => 0.0,
    }
}

/// Returns the names of all choices, by the name of their value.
fn choices(look: &Look) -> Result<HashMap<String, Vec<Arc<str>>>> {
    let list: Dictionary = look
        .sbox
        .read(find(look.sbox, &look.objects.map, CHOICES)?)?;
    let kinds: Vec<DictionaryEntry> = entries(look.sbox, list.entries, list.count)?;
    let mut choices = HashMap::new();
    for kind in kinds {
        let array: Ptr64 = Ptr64::new(kind.value.get());
        let count: i32 = look.sbox.read(Addr::from(array) + LENGTH)?;
        let mut names = Vec::new();
        for name in entries::<Ptr64>(look.sbox, array, count)? {
            names.push(text(look.sbox, name.into())?.into());
        }
        choices.insert(text(look.sbox, kind.key.into())?, names);
    }
    Ok(choices)
}

/// Returns where the signals of everyone are.
fn signals(look: &Look) -> Result<Ptr64<Dictionary>> {
    let class = find(look.sbox, &look.objects.map, RESETS)?;
    let systems: Dictionary = look
        .sbox
        .read(find(look.sbox, &look.objects.map, SYSTEMS)?)?;
    let mut systems: Vec<DictionaryEntry> = entries(look.sbox, systems.entries, systems.count)?;
    systems.retain(|system| !system.value.is_null());
    let mut batch = look.sbox.batch();
    let classes: Vec<_> = systems
        .iter()
        .map(|system| batch.add(system.value))
        .collect();
    let read = batch.read()?;
    let mut classes = classes.into_iter().zip(systems);
    let system = classes.find(|(start, _)| {
        let start = read.get(*start);
        start.is_ok_and(|start: HashSetEx| Addr::from(start.class) == class)
    });
    let Some((_, system)) = system else {
        let e = mat::Error::NoObject("nothing ends the signals of animations".to_owned());
        return Err(e.into());
    };
    Ok(look.read(system.value)?.get("_pending")?)
}

#[cfg(test)]
mod tests {
    use glam::{EulerRot, Quat, Vec3};
    use lycan_map::{Actor, Animations, Bone, Species, Value, Wardrobe};
    use mat::bytemuck::Zeroable;

    use super::super::{Fact, Word};
    use super::*;
    use crate::players::Sample;
    use crate::ring::Kind;
    use crate::session::{INTERVAL, Session, State};
    use crate::types::game_object::GameObject;

    /// Returns the notes and gestures of a model, for signals at these times in milliseconds.
    fn facts<const N: usize>(signals: [(u64, &str); N]) -> Vec<(Channel, u32)> {
        let choices = |names: &[&str]| names.iter().map(|name| Arc::from(*name)).collect();
        let mut motions = Motions::default();
        let directions = choices(&["UP", "DOWN", "LEFT", "RIGHT", "FAIL"]);
        motions.choices.insert(DIRECTION.to_owned(), directions);
        let actions = choices(&["NONE", "FALLING", "WAVE", "CLAP"]);
        motions.choices.insert(ACTION.to_owned(), actions);
        let start = Instant::now();
        for (time, text) in signals {
            motions.hear(&Event {
                kind: Kind::Signal,
                id: [1; 16],
                text: text.to_owned(),
                at: start + Duration::from_millis(time),
            });
        }
        let mut facts = Facts::default();
        for signal in &motions.new {
            motions.add_fact(0, signal, &mut facts);
        }
        let number = |word: &Word| match word {
            Word::Number(number) => *number,
            other => panic!("{other:?}"),
        };
        let value = |fact: &Fact| match fact.channel {
            Channel::Note => number(&fact.value[1]),
            _ => number(&fact.value[0]),
        };
        let facts = facts.list.iter();
        facts.map(|fact| (fact.channel, value(fact))).collect()
    }

    #[test]
    fn a_note_goes_where_the_last_direction_was() {
        let found = facts([
            (0, "fish_input_pressed"),
            (1, "fish_input_type LEFT"),
            (1, "fish_input_pressed"),
            (2, "fish_input_pressed"),
            (3, "fish_input_type FAIL"),
            (3, "fish_input_pressed"),
            (4, "jump"),
        ]);
        let directions = found.into_iter().map(|(channel, value)| {
            assert_eq!(channel, Channel::Note);
            value
        });
        assert_eq!(directions.collect::<Vec<_>>(), [LOST as u32, 2, 2, 4]);
    }

    #[test]
    fn a_signal_counts_once_even_if_the_next_one_cannot_be_read() {
        let signals = [1, 2].map(|name| {
            let mut signal = SignalEntry::zeroed();
            signal.name = Ptr64::new(name);
            signal
        });
        let mut motions = Motions::default();
        let mut added = Vec::new();
        for is_broken in [true, true, false, false] {
            let result = motions.note_new(signals.to_vec(), |_, signal| {
                if is_broken && *signal == signals[1] {
                    return Err(mat::Error::NoObject(String::new()).into());
                }
                added.push(*signal);
                Ok(())
            });
            assert_eq!(result.is_err(), is_broken);
        }
        assert_eq!(added, signals);
    }

    #[test]
    fn whoever_cannot_be_read_for_a_moment_is_not_new_after_that() {
        let [one, other] = [1, 2].map(|id| Guid([id; 16]));
        let mut motions = Motions::default();
        motions.meet(&[one].into(), [one].into());
        motions.meet(&[one, other].into(), HashSet::new());
        assert_eq!(motions.present, [one].into());
        motions.meet(&[other].into(), [other].into());
        assert_eq!(motions.present, [other].into());
    }

    #[test]
    fn a_gesture_counts_again_after_a_pause() {
        let found = facts([
            (0, "action WAVE"),
            (100, "action WAVE"),
            (250, "action WAVE"),
            (600, "action WAVE"),
            (610, "action CLAP"),
            (620, "action WAVE"),
        ]);
        assert_eq!(found, [(Channel::Gesture, 2); 3]);
    }

    #[test]
    fn numbers_only_change_in_whole_steps() {
        for (number, step, expected) in [
            (0.309, FINE, 0.3),
            (-0.004, FINE, 0.0),
            (199.6, COARSE, 200.0),
            (f32::NAN, COARSE, 0.0),
            (f32::INFINITY, FINE, 0.0),
        ] {
            let found = rounded(number, step);
            assert!((found - expected).abs() < 1e-5, "{number} became {found}");
        }
    }

    #[test]
    fn eyes_go_to_somebody_and_back() {
        let at = |weight| gaze([0.2, -0.1], weight)[0];
        assert_eq!(at(0.0), 0.0);
        assert!((at(0.5) - 0.1).abs() < 1e-5 && (at(1.0) - 0.2).abs() < 1e-5);
        assert!(at(0.1) < 0.02 && at(0.9) > 0.18);
        assert_eq!(gaze([f32::NAN, 0.1], 1.0)[0], 0.0);
    }

    const MODEL: &str = "Sandbox.Engine!Sandbox.SkinnedModelRenderer";

    /// Plays somebody along with the running game.
    struct Double {
        name: String,
        actor: Actor,
        seconds: f32,
        /// Is for how many seconds they have looked at somebody far to the side.
        looks: f32,
        weight: f32,
        /// Is how many degrees their head has to turn.
        aside: f32,
    }

    impl Double {
        /// Goes on with what the game said since the last time.
        fn go_on<'a>(
            &mut self,
            animations: &Animations,
            motions: impl Iterator<Item = &'a Motion>,
            seconds: f32,
        ) {
            for motion in motions {
                match motion {
                    Motion::Value {
                        name,
                        value: Setting::Number(weight),
                    } if **name == *"look_at_weight" => self.weight = *weight,
                    Motion::Value {
                        name,
                        value: Setting::Way { pitch, yaw },
                    } if **name == *LOOK => {
                        let [pitch, yaw] = [pitch, yaw].map(|angle| f32::from(*angle).to_radians());
                        self.aside = (pitch.cos() * yaw.cos()).acos().to_degrees();
                    }
                    _ => {}
                }
                apply(&mut self.actor, animations, motion.clone());
            }
            self.actor.step(animations, seconds);
            self.seconds += seconds;
            self.looks = match self.weight > 0.9 && self.aside > 20.0 {
                true => self.looks + seconds,
                false => 0.0,
            };
        }
    }

    /// Returns how a bone is turned against the whole body, if all bones above it are known.
    fn whole(body: &[Bone], bone: usize, turn: impl Fn(usize) -> Option<Quat>) -> Option<Quat> {
        let mut whole = turn(bone)?;
        let mut above = body[bone].parent;
        while let Some(bone) = above {
            whole = turn(bone)? * whole;
            above = body[bone].parent;
        }
        Some(whole)
    }

    /// Returns below which numbers half and most of a list are.
    fn shares(numbers: &mut [f32], most: f32) -> [f32; 2] {
        numbers.sort_unstable_by(f32::total_cmp);
        [0.5, most].map(|share| numbers[(numbers.len() as f32 * share) as usize])
    }

    fn apply(actor: &mut Actor, animations: &Animations, motion: Motion) {
        match motion {
            Motion::Value { name, value } => {
                let value = match value {
                    Setting::Number(number) => Value::Number(number),
                    Setting::Text(text) => Value::Name(text),
                    Setting::Way { pitch, yaw } => {
                        let [pitch, yaw] = [pitch, yaw].map(|angle| f32::from(angle).to_radians());
                        Value::Way(Quat::from_euler(EulerRot::ZYX, yaw, pitch, 0.0) * Vec3::X)
                    }
                };
                actor.set(animations, &name, value);
            }
            Motion::Signal { name, value, .. } => {
                let value = value.map_or(Value::Flag(true), Value::Name);
                actor.signal(animations, &name, value);
            }
            Motion::Tilt { .. } | Motion::Limb { .. } | Motion::Hips(_) => {}
        }
    }

    /// Returns how each bone of a player is turned, by its name, and nothing for a ragdoll.
    fn bones(look: &Look, sample: &Sample) -> Result<Option<HashMap<String, Quat>>> {
        let Some(mouse) = &sample.mouse else {
            return Ok(None);
        };
        let animation = look.follow(mouse, "PlayerAnimationController")?;
        if animation.is("Ragdolled")? {
            return Ok(None);
        }
        let model = look.follow(&animation, "PlayerModel")?;
        Ok(Some(turns(look, &model)?.1))
    }

    /// Returns the name of the object with a model, and how each of its bones is turned by its name.
    fn turns(look: &Look, model: &Object) -> Result<(String, HashMap<String, Quat>)> {
        let name = |at: Addr| text(look.sbox, look.sbox.read::<GameObject>(at)?.name.into());
        let bones: Ptr64<Dictionary> = model.get("boneToGameObject")?;
        let bones: Dictionary = look.sbox.read(bones)?;
        let bones: Vec<DictionaryEntry> = entries(look.sbox, bones.entries, bones.count)?;
        let mut turns = HashMap::new();
        for bone in bones {
            for at in [Addr::from(bone.key), bone.value.into()] {
                let Ok(object) = look.read(at) else { continue };
                let Ok(transform) = object.get::<Ptr64>("_gameTransform") else {
                    continue;
                };
                let local: [f32; 10] = look.read(transform)?.get("_targetLocal.Position._vec.X")?;
                turns.insert(name(at)?, Quat::from_slice(&local[6..]));
            }
        }
        let object: Ptr64<GameObject> = model.get("GameObject")?;
        Ok((name(object.into())?, turns))
    }

    #[test]
    #[ignore = "needs the files of the game, and s&box running with a player in Mouse Fishing"]
    fn everyone_is_posed_like_in_the_running_game() {
        const WARM_UP: f32 = 8.0;
        const TIME: f32 = 30.0;

        let wardrobe = Wardrobe::open("puddle_pond", 1024).unwrap().unwrap();
        let animations = wardrobe.animations.as_ref().unwrap();
        let body = &wardrobe.pieces[0].bones;
        let head = body.iter().position(|bone| bone.name == "head").unwrap();
        let mut session = Session::find().unwrap();
        let mut doubles: Vec<Double> = Vec::new();
        let start = Instant::now();
        let mut before = start;
        let mut all = Vec::new();
        let (mut heads, mut asides) = (Vec::new(), Vec::new());
        while start.elapsed().as_secs_f32() < TIME {
            let State::Playing(samples) = session.players().unwrap() else {
                std::thread::sleep(INTERVAL);
                continue;
            };
            let now = Instant::now();
            let (motions, _) = session.motions(&samples);
            let seconds = (now - before).as_secs_f32();
            before = now;
            for (player, sample) in samples.iter().enumerate() {
                let known = doubles.iter().position(|double| double.name == sample.name);
                let known = known.unwrap_or_else(|| {
                    doubles.push(Double {
                        name: sample.name.clone(),
                        actor: Actor::new(animations),
                        seconds: 0.0,
                        looks: 0.0,
                        weight: 0.0,
                        aside: 0.0,
                    });
                    doubles.len() - 1
                });
                let double = &mut doubles[known];
                let own = motions.iter().filter(|(who, _)| *who == player);
                double.go_on(animations, own.map(|(_, motion)| motion), seconds);
                if double.seconds < WARM_UP {
                    continue;
                }
                let turns = bones(&session.look(&samples).1, sample);
                let Ok(Some(turns)) = turns else { continue };
                let pose = double.actor.pose(animations).bones;
                let mut sum = 0.0;
                let mut count = 0.0;
                for (bone, placed) in body.iter().zip(&pose) {
                    // These two swing on their own.
                    if bone.name.starts_with("ear") || bone.name.starts_with("tail") {
                        continue;
                    }
                    let Some(turn) = turns.get(&bone.name) else {
                        continue;
                    };
                    sum += turn.normalize().angle_between(placed.turn).to_degrees();
                    count += 1.0;
                }
                all.push(sum / f32::max(count, 1.0));
                if double.looks > 1.0 {
                    let game = whole(body, head, |bone| turns.get(&body[bone].name).copied());
                    let own = whole(body, head, |bone| Some(pose[bone].turn)).unwrap();
                    let game = game.expect("the game should have every bone above the head");
                    heads.push(game.normalize().angle_between(own).to_degrees());
                    asides.push(double.aside);
                }
            }
            session.wait(&samples, INTERVAL.saturating_sub(now.elapsed()));
        }
        let [middle, most] = shares(&mut all, 0.95);
        println!(
            "{} looks, half below {middle}, 95 % below {most} degrees",
            all.len()
        );
        // Nobody knows how far someone was with an animation at the first look, so a few are off for long.
        assert!(middle < 1.0 && most < 10.0);
        assert!(heads.len() > 50, "hardly anybody looks at somebody else");
        let ([middle, most], [aside, _]) = (shares(&mut heads, 0.9), shares(&mut asides, 0.9));
        println!(
            "{} heads that turn by {aside} degrees, half below {middle}, 90 % below {most} degrees",
            heads.len()
        );
        assert!(middle < 3.0 && most < 10.0, "heads look somewhere else");
    }

    #[test]
    #[ignore = "needs the files of the game, and s&box running with a player in Mouse Fishing"]
    fn animals_are_posed_like_in_the_running_game() {
        const WARM_UP: f32 = 8.0;
        const TIME: f32 = 40.0;
        const SPECIES: [(&str, Species); 4] = [
            ("duck", Species::Duck),
            ("hamster", Species::Hamster),
            ("rat", Species::Rat),
            ("cat", Species::Cat),
        ];

        let wardrobes = SPECIES.map(|(_, species)| {
            let wardrobe = Wardrobe::open_animal("puddle_pond", 64, species);
            wardrobe.unwrap().unwrap()
        });
        let mut session = Session::find().unwrap();
        let mut actors: HashMap<Guid, Actor> = HashMap::new();
        let mut all: [Vec<f32>; 4] = Default::default();
        let start = Instant::now();
        let mut before = start;
        while start.elapsed().as_secs_f32() < TIME {
            let now = Instant::now();
            let State::Playing(samples) = session.players().unwrap() else {
                std::thread::sleep(INTERVAL);
                continue;
            };
            let (_, things) = session.motions(&samples);
            let seconds = (now - before).as_secs_f32();
            before = now;
            let look = session.look(&samples).1;
            for model in look.components(MODEL).unwrap() {
                let (name, turns) = turns(&look, &model).unwrap();
                let Some(at) = SPECIES.iter().position(|(own, _)| *own == name) else {
                    continue;
                };
                if turns.is_empty() {
                    continue;
                }
                let animations = wardrobes[at].animations.as_ref().unwrap();
                let id: Guid = model.get("_id._a").unwrap();
                let actor = actors.entry(id).or_insert_with(|| Actor::new(animations));
                let thing = things.iter().find(|thing| thing.model == Some(id));
                for motion in thing.into_iter().flat_map(|thing| &thing.motions) {
                    apply(actor, animations, motion.clone());
                }
                if thing.is_none() {
                    for (name, entry) in stored::entries(&look, &model).unwrap() {
                        let Some(name) = name.text() else { continue };
                        let [x, y, z, _] = entry.numbers.map(f32::from_bits);
                        let value = match name.to_lowercase().as_str() {
                            "active" => Value::Flag(entry.integer() == 1),
                            "looktarget" | "look_target" => Value::Way(Vec3::new(x, y, z)),
                            _ => Value::Number(x),
                        };
                        actor.set(animations, &name, value);
                    }
                }
                actor.step(animations, seconds);
                if start.elapsed().as_secs_f32() < WARM_UP {
                    continue;
                }
                let pose = actor.pose(animations).bones;
                let bones = wardrobes[at].pieces[0].bones.iter().zip(&pose);
                let apart = bones.filter_map(|(bone, placed)| {
                    let turn = turns.get(&bone.name)?;
                    Some(turn.normalize().angle_between(placed.turn).to_degrees())
                });
                let apart: Vec<f32> = apart.collect();
                all[at].push(apart.iter().sum::<f32>() / apart.len() as f32);
            }
            session.wait(&samples, INTERVAL.saturating_sub(now.elapsed()));
        }
        for ((name, _), all) in SPECIES.iter().zip(&mut all) {
            let [middle, most] = shares(all, 0.95);
            println!(
                "{name}: {} looks, half below {middle}, 95 % below {most} degrees",
                all.len()
            );
            // Nobody knows how far they were with a loop at the first look, and ducks paddle fast.
            assert!(middle < 10.0 && most < 20.0, "{name} looks different");
        }
    }
}
