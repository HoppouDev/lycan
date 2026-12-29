//! Reads what the animations of everyone follow.
//!
//! The game gives each model values, which stay, and signals, which are gone after the next frame.

use std::collections::{HashMap, HashSet};
use std::mem;
use std::sync::Arc;
use std::time::{Duration, Instant};

use lycan_recording::motion::{FACE, Motion, Setting};
use mat::{Addr, Memory, Ptr64};

use super::{Look, stored};
use crate::error::Result;
use crate::game::{entries, find, text};
use crate::objects::Object;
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

/// Is the only signal that has a value of its own.
const ACTION: &str = "action";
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
const FINE: f32 = 0.02;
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
    actions: HashMap<Addr, (Arc<str>, Instant)>,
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
    model: Addr,
    name: Arc<str>,
    value: Option<Arc<str>>,
    at: Instant,
}

impl Default for Motions {
    fn default() -> Self {
        Motions {
            choices: HashMap::new(),
            signals: None,
            version: 0,
            known: Vec::new(),
            actions: HashMap::new(),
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
        for signal in &signals {
            // One that is not gone yet was already noticed.
            if !self.known.contains(signal) {
                self.add(look, signal)?;
            }
        }
        self.version = list.version;
        self.known = signals;
        Ok(())
    }

    fn add(&mut self, look: &Look, signal: &SignalEntry) -> Result<()> {
        let at = Instant::now();
        let model = signal.model.into();
        let name = text(look.sbox, signal.name.into())?;
        let mut value = None;
        if name == ACTION {
            let [action] = stored::read(look, &look.read(model)?, [ACTION])?;
            let Some(action) = action.and_then(|action| self.choice(ACTION, action)) else {
                return Ok(());
            };
            let before = self.actions.insert(model, (Arc::clone(&action), at));
            if before.is_some_and(|(last, seen)| last == action && at - seen < PAUSE) {
                return Ok(());
            }
            value = Some(action);
        }
        self.new.push(Signal {
            model,
            name: name.into(),
            value,
            at,
        });
        Ok(())
    }

    /// Returns what a number stands for, if it is a choice.
    fn choice(&self, name: &str, number: i32) -> Option<Arc<str>> {
        let choices = self.choices.get(name)?;
        choices.get(usize::try_from(number).ok()?).cloned()
    }

    /// Adds the values of everyone as they are now, and the signals since the last time.
    pub(super) fn read(&mut self, look: &Look, motions: &mut Vec<(usize, Motion)>) -> Result<()> {
        if self.choices.is_empty() {
            self.choices = choices(look)?;
        }
        // The garbage collector can move the signals at any time.
        self.signals = Some(signals(look)?);
        let mut models = Vec::new();
        let mut present = HashSet::new();
        let result = look.each(|player, mouse| {
            let animation = look.follow(mouse, "PlayerAnimationController")?;
            let model = look.follow(&animation, "PlayerModel")?;
            models.push((model.at(), player));
            let id: Guid = mouse.get("_id._a")?;
            let values = self.values(look, mouse, &animation, &model)?;
            let values = values.into_iter().map(|(name, value)| Motion::Value {
                name: name.into(),
                value,
            });
            motions.extend(values.map(|motion| (player, motion)));
            let [pitch, roll] = look.samples[player].tilt;
            motions.push((player, Motion::Tilt { pitch, roll }));
            if !self.present.contains(&id)
                && let Some(value) = self.lasting(look, &model)?
            {
                let signal = Motion::Signal {
                    name: ACTION.into(),
                    value: Some(value),
                    ago: Duration::ZERO,
                };
                motions.push((player, signal));
            }
            present.insert(id);
            Ok(())
        });
        for signal in self.new.drain(..) {
            // Whoever left has no model any more.
            let Some((_, player)) = models.iter().find(|(model, _)| *model == signal.model) else {
                continue;
            };
            let motion = Motion::Signal {
                name: signal.name,
                value: signal.value,
                ago: signal.at.elapsed(),
            };
            motions.push((*player, motion));
        }
        self.present = present;
        self.actions.retain(|_, (_, seen)| seen.elapsed() < PAUSE);
        mem::replace(&mut self.result, Ok(())).and(result)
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

/// Returns whether a stored value moves anything until it changes.
fn is_used(name: &str) -> bool {
    !SIGNALS.contains(&name) && !UNUSED.contains(&name) && !name.starts_with(HANDS)
}

/// Returns a number in whole steps, or 0 for one that is none.
fn rounded(number: f32, step: f32) -> f32 {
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
    use lycan_map::{Actor, Animations, Value, Wardrobe};

    use super::*;
    use crate::players::Sample;
    use crate::session::{INTERVAL, Session, State};
    use crate::types::game_object::GameObject;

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

    /// Plays somebody along with the running game.
    struct Double {
        name: String,
        actor: Actor,
        seconds: f32,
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
            Motion::Tilt { .. } => {}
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
                let name = look.sbox.read::<GameObject>(at)?.name;
                let local: [f32; 10] = look.read(transform)?.get("_targetLocal.Position._vec.X")?;
                let turn = Quat::from_slice(&local[6..]);
                turns.insert(text(look.sbox, name.into())?, turn);
            }
        }
        Ok(Some(turns))
    }

    #[test]
    #[ignore = "needs the files of the game, and s&box running with a player in Mouse Fishing"]
    fn everyone_is_posed_like_in_the_running_game() {
        const WARM_UP: f32 = 8.0;
        const TIME: f32 = 30.0;

        let wardrobe = Wardrobe::open("puddle_pond").unwrap().unwrap();
        let animations = wardrobe.animations.as_ref().unwrap();
        let body = &wardrobe.pieces[0].bones;
        let mut session = Session::find().unwrap();
        let mut doubles: Vec<Double> = Vec::new();
        let start = Instant::now();
        let mut before = start;
        let mut all = Vec::new();
        while start.elapsed().as_secs_f32() < TIME {
            let State::Playing(samples) = session.players().unwrap() else {
                std::thread::sleep(INTERVAL);
                continue;
            };
            let now = Instant::now();
            let motions = session.motions(&samples);
            let seconds = (now - before).as_secs_f32();
            before = now;
            for (player, sample) in samples.iter().enumerate() {
                let known = doubles.iter().position(|double| double.name == sample.name);
                let known = known.unwrap_or_else(|| {
                    doubles.push(Double {
                        name: sample.name.clone(),
                        actor: Actor::new(animations),
                        seconds: 0.0,
                    });
                    doubles.len() - 1
                });
                let double = &mut doubles[known];
                for (_, motion) in motions.iter().filter(|(who, _)| *who == player) {
                    apply(&mut double.actor, animations, motion.clone());
                }
                double.actor.step(animations, seconds);
                double.seconds += seconds;
                if double.seconds < WARM_UP {
                    continue;
                }
                let turns = bones(&session.look(&samples).1, sample);
                let Ok(Some(turns)) = turns else { continue };
                let pose = double.actor.pose(animations);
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
            }
            session.wait(&samples, INTERVAL.saturating_sub(now.elapsed()));
        }
        all.sort_unstable_by(f32::total_cmp);
        let [middle, most] = [0.5, 0.95].map(|share| all[(all.len() as f32 * share) as usize]);
        println!(
            "{} looks, half below {middle}, 95 % below {most} degrees",
            all.len()
        );
        // Nobody knows how far someone was with an animation at the first look, so a few are off for long.
        assert!(middle < 1.0 && most < 10.0);
    }
}
