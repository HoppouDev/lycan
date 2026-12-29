//! Reads the poses of an animation.

use std::f32::consts::{FRAC_1_SQRT_2, SQRT_2};

use glam::{Quat, Vec3};
use heatel::kv3::Value;

use super::Skeleton;
use super::pose::{Placed, Pose};
use crate::error::Error;
use crate::json;
use crate::kv3::{self, float, list, number, numbers};
use crate::resource::Resource;

/// Is the most frames of an animation, which is far more than any of the game has.
const MOST_FRAMES: usize = 4096;
/// Is the largest part of a packed rotation.
const LARGEST_TURN: u16 = 0x7fff;
/// Is the largest part of a packed place.
const LARGEST_PLACE: f32 = u16::MAX as f32;

/// Is an animation, with a pose for each of its frames.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Clip {
    pub(super) seconds: f32,
    /// Are its poses at equal distances from start to end, and never none.
    frames: Vec<Pose>,
}

/// Says how a bone moves in a file.
struct Track {
    /// Is where its numbers start in those of a frame.
    start: usize,
    /// Is its rotation if that never changes.
    turn: Option<Quat>,
    low: Vec3,
    /// Is how far it moves from there, if it does.
    way: Option<Vec3>,
}

impl Clip {
    /// Creates an animation from its poses, of which there has to be one.
    #[cfg(feature = "samples")]
    pub(super) fn new(seconds: f32, frames: Vec<Pose>) -> Self {
        Clip { seconds, frames }
    }

    /// Reads an animation, whose bones get the order of the body.
    pub(super) fn read(file: &Resource, skeleton: &Skeleton) -> Result<Self, Error> {
        let data = kv3::read(file.block("DATA")?)?;
        let tracks = list(&data, "m_trackCompressionSettings").iter();
        let tracks: Option<Vec<_>> = tracks.map(Track::read).collect();
        let tracks = tracks.ok_or(Error::Unknown("track"))?;
        if tracks.len() != skeleton.bones.len() {
            return Err(Error::Missing("bone"));
        }
        let packed = list(&data, "m_compressedPoseData").iter();
        let packed = packed.map(|number| u16::try_from(number.as_u64()?).ok());
        let packed: Vec<u16> = packed.collect::<Option<_>>().ok_or(Error::Short)?;
        let starts = list(&data, "m_compressedPoseOffsets");
        if starts.is_empty() || starts.len() > MOST_FRAMES {
            return Err(Error::Unknown("number of frames"));
        }
        let adds = data.get("m_bIsAdditive").and_then(Value::as_bool);
        let still = match adds {
            Some(true) => vec![Placed::default(); skeleton.rest.len()],
            _ => skeleton.rest.clone(),
        };
        let frames = starts.iter().map(|start| {
            let start = usize::try_from(start.as_u64()?).ok()?;
            let numbers = packed.get(start..)?;
            let mut pose = still.clone();
            for (track, bone) in tracks.iter().zip(&skeleton.bones) {
                let placed = track.unpack(numbers)?;
                if let Some(bone) = bone {
                    pose[*bone] = placed;
                }
            }
            Some(pose)
        });
        Ok(Clip {
            seconds: float(&data, "m_flDuration").unwrap_or(0.0).max(0.0),
            frames: frames.collect::<Option<_>>().ok_or(Error::Short)?,
        })
    }

    /// Returns the pose at a share of the whole time.
    pub(super) fn pose(&self, share: f32) -> Pose {
        let last = self.frames.len() - 1;
        let at = share.clamp(0.0, 1.0) * last as f32;
        let before = (at as usize).min(last);
        let after = (before + 1).min(last);
        let bones = self.frames[before].iter().zip(&self.frames[after]);
        let share = at - before as f32;
        bones
            .map(|(before, after)| before.toward(after, share))
            .collect()
    }
}

impl Track {
    fn read(track: &Value) -> Option<Self> {
        let is = |name| track.get(name).and_then(Value::as_bool);
        let mut ranges = [[0.0; 2]; 3];
        let axes = [
            "m_translationRangeX",
            "m_translationRangeY",
            "m_translationRangeZ",
        ];
        for (range, axis) in ranges.iter_mut().zip(axes) {
            let axis = track.get(axis)?;
            *range = [
                float(axis, "m_flRangeStart")?,
                float(axis, "m_flRangeLength")?,
            ];
        }
        let turn = json::turn(numbers(track.get("m_constantRotation")?)?);
        Some(Track {
            start: number(track, "m_nTrackReadOffset")?,
            turn: is("m_bIsRotationStatic")?.then_some(turn),
            low: ranges.map(|[start, _]| start).into(),
            way: (!is("m_bIsTranslationStatic")?).then(|| ranges.map(|[_, length]| length).into()),
        })
    }

    /// Returns where the bone is, from the numbers of a frame.
    fn unpack(&self, numbers: &[u16]) -> Option<Placed> {
        let mut parts = numbers.get(self.start..)?.as_chunks::<3>().0.iter();
        let turn = match self.turn {
            Some(turn) => turn,
            None => turn(*parts.next()?),
        };
        let place = match self.way {
            Some(way) => {
                let share = parts.next()?.map(|part| f32::from(part) / LARGEST_PLACE);
                self.low + way * Vec3::from(share)
            }
            None => self.low,
        };
        Some(Placed { place, turn })
    }
}

/// Unpacks a rotation, whose largest part is left out because the others say what it is.
fn turn(packed: [u16; 3]) -> Quat {
    let [first, second, _] = packed;
    let largest = usize::from(first >> 15) * 2 + usize::from(second >> 15);
    let parts = packed.map(|part| {
        let share = f32::from(part & LARGEST_TURN) / f32::from(LARGEST_TURN);
        share * SQRT_2 - FRAC_1_SQRT_2
    });
    let rest = 1.0 - parts.iter().map(|part| part * part).sum::<f32>();
    let mut others = parts.into_iter();
    let all = std::array::from_fn(|i| match i == largest {
        true => rest.max(0.0).sqrt(),
        false => others.next().unwrap_or_default(),
    });
    json::turn(all)
}

#[cfg(test)]
pub(super) mod tests {
    use serde_json::{Value as Json, json};

    use super::*;
    use crate::kv3::tests::write;
    use crate::resource::tests::{Packing, file};

    /// Writes an animation of two bones, of which the second turns and moves along z.
    ///
    /// Each frame has the packed turn and the share of the way.
    pub(in crate::animation) fn compile(frames: &[([u16; 3], u16)], adds: bool) -> Vec<u8> {
        let range =
            |start: f32, length: f32| json!({ "m_flRangeStart": start, "m_flRangeLength": length });
        let track = |start: usize, still: bool| -> Json {
            json!({
                "m_translationRangeX": range(0.0, 0.0), "m_translationRangeY": range(0.0, 0.0),
                "m_translationRangeZ": range(1.0, 4.0), "m_nTrackReadOffset": start,
                "m_constantRotation": [0.0, 0.0, 0.0, 1.0],
                "m_bIsRotationStatic": still, "m_bIsTranslationStatic": still,
            })
        };
        let packed = frames.iter().flat_map(|(turn, way)| {
            let [a, b, c] = *turn;
            [a, b, c, 0, 0, *way]
        });
        let starts: Vec<usize> = (0..frames.len()).map(|frame| frame * 6).collect();
        let data = json!({
            "m_flDuration": 2.0, "m_bIsAdditive": adds,
            "m_trackCompressionSettings": [track(0, true), track(0, false)],
            "m_compressedPoseData": packed.collect::<Vec<_>>(), "m_compressedPoseOffsets": starts,
        });
        file(&[("DATA", &write(&data, Packing::Packed))], b"")
    }

    /// Is no turn, with the last part as the largest.
    pub(in crate::animation) const NONE: [u16; 3] = [0xc000, 0xc000, 0x4000];
    /// Is a quarter turn around z.
    pub(in crate::animation) const QUARTER: [u16; 3] = [0xc000, 0xc000, 0x7fff];

    /// Returns an animation in which the second of two bones goes from one height to another.
    pub(in crate::animation) fn rising(seconds: f32, heights: [f32; 2]) -> Clip {
        let frames = heights.map(|height| {
            let place = Vec3::Z * height;
            let turn = Quat::IDENTITY;
            vec![Placed::default(), Placed { place, turn }]
        });
        Clip {
            seconds,
            frames: frames.into(),
        }
    }

    fn skeleton() -> Skeleton {
        let rest = Placed {
            place: Vec3::X,
            turn: Quat::IDENTITY,
        };
        Skeleton {
            // The body counts its bones the other way around, and has one more.
            bones: vec![Some(2), Some(0)],
            rest: vec![rest; 3],
            masks: Vec::new(),
        }
    }

    fn read(bytes: Vec<u8>) -> Result<Clip, Error> {
        Clip::read(&Resource::new(bytes)?, &skeleton())
    }

    #[test]
    fn bones_are_between_two_frames() {
        let clip = read(compile(&[(NONE, 0), (QUARTER, u16::MAX)], false)).unwrap();
        assert_eq!(clip.seconds, 2.0);
        for (share, angle, height) in [(0.0, 0.0, 1.0), (0.5, 45.0, 3.0), (1.0, 90.0, 5.0)] {
            let pose = clip.pose(share);
            let turn = Quat::from_rotation_z(f32::to_radians(angle));
            assert!(pose[0].turn.abs_diff_eq(turn, 1e-3), "{:?}", pose[0]);
            assert!(pose[0].place.abs_diff_eq(Vec3::Z * height, 1e-3));
            // This bone is in no animation.
            assert_eq!(pose[1].place, Vec3::X);
        }
    }

    #[test]
    fn what_is_added_moves_no_other_bones() {
        let clip = read(compile(&[(NONE, 0)], true)).unwrap();
        assert_eq!(clip.pose(0.7)[1], Placed::default());
    }

    #[test]
    fn rejects_frames_that_are_missing() {
        assert!(read(compile(&[], false)).is_err());
        let data = json!({ "m_compressedPoseOffsets": [0], "m_compressedPoseData": [1] });
        let bytes = file(&[("DATA", &write(&data, Packing::Plain))], b"");
        assert!(matches!(read(bytes), Err(Error::Missing("bone"))));
    }
}
