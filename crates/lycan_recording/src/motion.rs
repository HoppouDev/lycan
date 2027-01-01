//! Tells what the animations of somebody follow.

use std::sync::Arc;
use std::time::Duration;

use glam::{Quat, Vec3};

use crate::change::{Change, Channel};
use crate::turn;

/// Is the value with the name of the face that someone makes, which is empty for their own.
///
/// The game does not count it as a value of its animations.
pub const FACE: &str = "face";

/// Are the values that say how far the eyes look to the side and up, as shares of half a face.
///
/// The game does not count them as values of its animations either.
pub const EYES: [&str; 2] = ["eye_x", "eye_y"];

/// Is the value that is 1 while someone lies around as a ragdoll, whose limbs follow no animation.
pub const RAGDOLL: &str = "ragdolled";

/// Is the bone of the hips, on which all others of a ragdoll hang.
pub const HIPS: &str = "pelvis";

/// Counts the parts of a degree that a tilt has in a file.
const TENTHS: f32 = 10.0;

/// Is a part of what the animations of somebody follow.
#[derive(Clone, Debug, PartialEq)]
pub enum Motion {
    /// Is a value that stays until it gets another one.
    Value {
        /// Is what the game calls it, such as `move_speed`.
        name: Arc<str>,
        /// Is what it is from now on.
        value: Setting,
    },
    /// Is a value that only lasts for a moment, such as one that starts a jump.
    Signal {
        /// Is what the game calls it, such as `jump`.
        name: Arc<str>,
        /// Is missing when only the signal itself says something.
        value: Option<Arc<str>>,
        /// Is how long before the capture this was.
        ago: Duration,
    },
    /// Is how the whole body is tilted from now on, such as on a swing.
    ///
    /// The body first rolls over its right side, then turns down by the pitch, and then turns to its yaw.
    Tilt {
        /// Is in degrees.
        pitch: f32,
        /// Is in degrees.
        roll: f32,
    },
    /// Is how a limb of a ragdoll is turned in the world of the game from now on.
    Limb {
        /// Is the name of its bone.
        bone: Arc<str>,
        /// Is with z up.
        turn: Quat,
    },
    /// Is where the hips of a ragdoll are in the world from now on, in inches with z up.
    Hips(Vec3),
}

/// Is what an animation follows.
#[derive(Clone, Debug, PartialEq)]
pub enum Setting {
    /// Is also 1 for yes and 0 for no.
    Number(f32),
    /// Is one of a few choices, such as `BITE`.
    Text(Arc<str>),
    /// Is a direction from the body in whole degrees, with a positive pitch down and a positive yaw to the left.
    Way {
        /// Is how far down it goes.
        pitch: i16,
        /// Is how far to the left it goes.
        yaw: i16,
    },
}

/// Is between the name of an animal and that of what its animations follow.
const OF: char = '/';

impl Motion {
    /// Returns this as that of a thing, whose name goes in front.
    #[must_use]
    pub fn of_thing(self, thing: &str) -> Self {
        self.renamed(|name| format!("{thing}{OF}{name}").into())
    }

    /// Takes the name of the thing off, unless there is none.
    pub fn split_thing(self) -> Option<(Arc<str>, Self)> {
        let (Motion::Value { name, .. } | Motion::Signal { name, .. }) = &self else {
            return None;
        };
        let (thing, name) = name.rsplit_once(OF)?;
        let (thing, name) = (thing.into(), name.into());
        Some((thing, self.renamed(|_| name)))
    }

    fn renamed(self, rename: impl FnOnce(&str) -> Arc<str>) -> Self {
        match self {
            Motion::Value { name, value } => Motion::Value {
                name: rename(&name),
                value,
            },
            Motion::Signal { name, value, ago } => Motion::Signal {
                name: rename(&name),
                value,
                ago,
            },
            other => other,
        }
    }

    /// Reads a change of the recording that has these texts, unless it is about something else.
    pub fn read(change: &Change, texts: &[Arc<str>]) -> Option<Self> {
        let text = |line: u32| texts.get(line as usize).cloned();
        let [first, second, third] = change.value();
        match change.channel()? {
            Channel::Motion => Some(Motion::Value {
                name: text(first)?,
                value: match second {
                    0 => Setting::Number(f32::from_bits(third)),
                    1 => Setting::Text(text(third)?),
                    2 => Setting::Way {
                        pitch: (third & 0xffff) as i16,
                        yaw: (third >> 16) as i16,
                    },
                    _ => return None,
                },
            }),
            Channel::Signal => Some(Motion::Signal {
                ago: Duration::from_millis(first.into()),
                name: text(second)?,
                value: text(third).filter(|text| !text.is_empty()),
            }),
            Channel::Tilt => {
                let [pitch, roll] =
                    [first, second].map(|angle| angle.cast_signed() as f32 / TENTHS);
                Some(Motion::Tilt { pitch, roll })
            }
            Channel::LimbTurn => Some(Motion::Limb {
                bone: text(first)?,
                turn: turn::unpack([second, third])?,
            }),
            Channel::HipPlace => {
                let place = Vec3::from_array(change.value().map(f32::from_bits));
                place.is_finite().then_some(Motion::Hips(place))
            }
            _ => None,
        }
    }

    /// Returns its channel and the numbers that this has there, where `line` returns the line of a text.
    ///
    /// # Errors
    ///
    /// Fails when `line` does.
    pub fn write<E>(
        &self,
        mut line: impl FnMut(&str) -> Result<u32, E>,
    ) -> Result<(Channel, [u32; 3]), E> {
        Ok(match self {
            Motion::Value { name, value } => {
                let name = line(name)?;
                let [kind, number] = match value {
                    // Adding 0 turns -0 into the same bits.
                    Setting::Number(number) => [0, (number + 0.0).to_bits()],
                    Setting::Text(text) => [1, line(text)?],
                    Setting::Way { pitch, yaw } => {
                        let [pitch, yaw] = [pitch, yaw].map(|angle| u32::from(*angle as u16));
                        [2, pitch | yaw << 16]
                    }
                };
                (Channel::Motion, [name, kind, number])
            }
            Motion::Signal { name, value, ago } => {
                let name = line(name)?;
                let value = line(value.as_deref().unwrap_or_default())?;
                (Channel::Signal, [ago.as_millis() as u32, name, value])
            }
            Motion::Tilt { pitch, roll } => {
                let tenths = |angle: f32| ((angle * TENTHS).round() as i32).cast_unsigned();
                (Channel::Tilt, [tenths(*pitch), tenths(*roll), 0])
            }
            Motion::Limb { bone, turn } => {
                let [first, second] = turn::write(*turn);
                (Channel::LimbTurn, [line(bone)?, first, second])
            }
            Motion::Hips(place) => {
                // Adding 0 turns -0 into the same bits.
                let place = (*place + Vec3::ZERO).to_array();
                (Channel::HipPlace, place.map(f32::to_bits))
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use std::convert::Infallible;

    use super::*;

    #[test]
    fn the_name_of_an_animal_comes_off_again() {
        let flap = Motion::Signal {
            name: "action_flap".into(),
            value: None,
            ago: Duration::ZERO,
        };
        let named = flap.clone().of_thing("duck/1 3f2a91c0");
        assert_eq!(
            named.split_thing(),
            Some(("duck/1 3f2a91c0".into(), flap.clone()))
        );
        assert_eq!(flap.split_thing(), None);
    }

    #[test]
    fn motions_come_back_from_a_file() {
        let value = |name: &str, value| Motion::Value {
            name: name.into(),
            value,
        };
        for motion in [
            value("move_speed", Setting::Number(-1.5)),
            value("fishing_state", Setting::Text("BITE".into())),
            value(
                "look_target",
                Setting::Way {
                    pitch: -80,
                    yaw: 179,
                },
            ),
            Motion::Signal {
                name: "jump".into(),
                value: None,
                ago: Duration::from_millis(12),
            },
            Motion::Signal {
                name: "action".into(),
                value: Some("WAVE".into()),
                ago: Duration::ZERO,
            },
            Motion::Tilt {
                pitch: -12.5,
                roll: 3.1,
            },
            Motion::Limb {
                bone: HIPS.into(),
                turn: Quat::IDENTITY,
            },
            Motion::Hips(Vec3::new(-3188.7, 0.1, 667.0)),
        ] {
            let mut texts: Vec<Arc<str>> = Vec::new();
            let line = |text: &str| {
                texts.push(text.into());
                Ok::<_, Infallible>(texts.len() as u32 - 1)
            };
            let Ok((channel, numbers)) = motion.write(line);
            let change = Change::new(None, channel, numbers);
            assert_eq!(Motion::read(&change, &texts), Some(motion));
            // Half a recording can miss the last text.
            if !matches!(channel, Channel::Tilt | Channel::HipPlace) {
                assert_eq!(Motion::read(&change, &[]), None);
            }
        }
        let ping = Change::new(None, Channel::Ping, [0; 3]);
        assert_eq!(Motion::read(&ping, &[]), None);
    }
}
