//! Knows what the animations of everyone followed when.

use std::sync::Arc;
use std::time::Duration;

use bevy::math::Vec2;
use bevy::platform::collections::HashMap;
use lycan::session::INTERVAL;
use lycan_recording::change::Changes;
use lycan_recording::gear::Gear;
use lycan_recording::motion::{Motion, Setting};
use lycan_recording::{PlayerId, UnixTime};

use super::gear::Gears;

/// Is the value that says whether somebody wants to have their rod in the hand.
const HELD: &str = "item_held";
/// Is the signal that begins an action.
const ACTION: &str = "action";
/// Are on for as long as an action goes on.
const LASTING: [&str; 2] = ["action_loop", "action_loop_idle"];

/// Has what the animations of everyone followed, which older recordings don't know.
#[derive(Debug, Default)]
pub(crate) struct Motions {
    tracks: HashMap<PlayerId, Track>,
    /// Has what they have for fishing.
    pub(crate) gear: Gears,
}

/// Has what the animations of someone followed, in the order of time.
#[derive(Debug, Default)]
struct Track {
    moves: Vec<(UnixTime, Motion)>,
    /// Has how far the body was tilted down and to its right since when, in degrees.
    tilts: Vec<(UnixTime, Vec2)>,
    /// Has the last value of each name, which spares keeping the same one again.
    last: HashMap<Arc<str>, Setting>,
}

impl Motions {
    /// Reads what the changes of a recording say.
    pub(super) fn read(changes: &Changes) -> Self {
        let texts: Vec<Arc<str>> = changes.texts().iter().map(|text| (**text).into()).collect();
        let mut motions = Motions::default();
        for index in 0..changes.len() {
            let (capture, changed) = changes.get(index);
            // Those of a player are next to each other.
            for changed in changed.chunk_by(|a, b| a.player() == b.player()) {
                let found = changed
                    .iter()
                    .filter_map(|change| Motion::read(change, &texts));
                let Some(player) = changed[0].player() else {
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
    pub(crate) fn add(&mut self, player: PlayerId, time: UnixTime, motions: Vec<Motion>) {
        if motions.is_empty() {
            return;
        }
        let track = self.tracks.entry(player).or_default();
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
                    if track.last.get(&name) != Some(&value) {
                        if *name == *HELD {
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
                    if track.tilts.last().is_none_or(|(_, last)| *last != tilt) {
                        track.tilts.push((time, tilt));
                    }
                }
            }
        }
        signals.sort_by_key(|(time, _)| *time);
        track.moves.append(&mut signals);
    }

    /// Returns whether anything is known about someone.
    pub(crate) fn knows(&self, player: PlayerId) -> bool {
        self.tracks.contains_key(&player)
    }

    /// Returns what changed after a time and up to another one.
    pub(crate) fn between(
        &self,
        player: PlayerId,
        from: UnixTime,
        to: UnixTime,
    ) -> &[(UnixTime, Motion)] {
        let moves = self.moves(player);
        let place = |time| moves.partition_point(|(at, _)| *at <= time);
        let end = place(to);
        &moves[place(from).min(end)..end]
    }

    /// Returns every value that someone had at a time, and the signal of an action that went on.
    pub(crate) fn at(&self, player: PlayerId, time: UnixTime) -> Vec<Motion> {
        let moves = self.moves(player);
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
        let Some(track) = self.tracks.get(&player) else {
            return Vec2::ZERO;
        };
        let tilts = &track.tilts;
        let next = tilts.partition_point(|(since, _)| since.since_epoch() <= time);
        let Some((_, before)) = next.checked_sub(1).map(|before| tilts[before]) else {
            return Vec2::ZERO;
        };
        // It stayed the same until the capture before the next one.
        let share = tilts.get(next).map_or(0.0, |(since, _)| {
            let left = since.since_epoch().saturating_sub(time);
            1.0 - left.div_duration_f32(INTERVAL).min(1.0)
        });
        before.lerp(tilts.get(next).map_or(before, |(_, after)| *after), share)
    }

    fn moves(&self, player: PlayerId) -> &[(UnixTime, Motion)] {
        let track = self.tracks.get(&player);
        track.map_or(&[], |track| &track.moves)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::fs;

    use bevy::math::Vec3;
    use lycan_recording::change::Change;
    use lycan_recording::format::{CHANGES, Entry, TEXTS};
    use lycan_recording::samples::recording;
    use lycan_recording::{Captures, MapId};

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
        assert!(motions.knows(YOU) && !motions.knows(1.into()));
        assert_eq!(motions.at(1.into(), time(9000)), []);
        assert_eq!(motions.between(1.into(), time(0), time(9000)), []);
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
        let folder = std::env::temp_dir().join(format!("lycan-motions-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let mut texts = String::new();
        let mut lines = 0;
        let mut line = |text: &str| {
            texts.push_str(text);
            texts.push('\n');
            lines += 1;
            Ok::<_, std::convert::Infallible>(lines - 1)
        };
        let clap = signal("action", Some("CLAP"), 20);
        let mut slots = Vec::new();
        for (player, motion) in [(0, value("wet", 1.0)), (1, clap.clone())] {
            let Ok((channel, numbers)) = motion.write(&mut line);
            slots.push(Entry::from(Change::new(
                Some(player.into()),
                channel,
                numbers,
            )));
        }
        let mut written = Captures::default();
        written.push(time(1000), MapId::default(), slots);
        fs::write(folder.join(CHANGES), written.as_bytes()).unwrap();
        fs::write(folder.join(TEXTS), texts).unwrap();
        let motions = Motions::read(&Changes::open(&folder).unwrap());
        fs::remove_dir_all(&folder).unwrap();

        let all = |player| motions.between(player, time(0), time(9000));
        assert_eq!(all(YOU), [(time(1000), value("wet", 1.0))]);
        assert_eq!(all(1.into()), [(time(980), clap)]);
    }
}
