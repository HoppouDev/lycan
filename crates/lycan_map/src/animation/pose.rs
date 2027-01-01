//! Has the poses of a body, and mixes them.

use std::iter;
use std::sync::Arc;

use glam::{EulerRot, FloatExt, Quat, Vec3};

use super::Animations;
use super::graph::{Aim, Graph, Mask, Node};

/// Says what form a body has at a moment.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pose {
    /// Says where each bone of the body is, seen from the one that it hangs on.
    pub bones: Vec<Placed>,
    /// Says how much of each of its morphs can be seen, in which all that are missing are 0.
    pub morphs: Vec<f32>,
}

/// Is where a bone is, seen from the one that it hangs on.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Placed {
    /// Is its place in inches.
    pub place: Vec3,
    /// Is how it is turned.
    pub turn: Quat,
}

/// Says of which animations a pose consists, so that only poses that are shown are calculated.
#[derive(Clone, Debug, Default)]
pub(super) enum Blended {
    /// Moves no bone.
    #[default]
    Zero,
    Clip {
        clip: usize,
        share: f32,
    },
    Held(Arc<Pose>),
    /// Has something on top of something else.
    Both(Box<Cover>),
    /// Turns some bones to an aim.
    Aimed {
        below: Box<Blended>,
        /// Is the number of the node that says which bones.
        node: usize,
        pitch: f32,
        yaw: f32,
        weight: f32,
    },
}

/// Is a pose on top of another one.
#[derive(Clone, Debug)]
pub(super) struct Cover {
    below: Blended,
    above: Blended,
    share: f32,
    mask: Option<Mask>,
    /// Says whether it is added instead of replacing the other one.
    adds: bool,
}

impl From<Vec<Placed>> for Pose {
    fn from(bones: Vec<Placed>) -> Self {
        Pose {
            bones,
            morphs: Vec::new(),
        }
    }
}

impl Pose {
    /// Returns what is a share of the way from here to another pose of the same body.
    pub(crate) fn toward(&self, other: &Self, share: f32) -> Self {
        let bones = self.bones.iter().zip(&other.bones);
        let morphs = self.morphs.iter().zip(&other.morphs);
        Pose {
            bones: bones.map(|(from, to)| from.toward(to, share)).collect(),
            morphs: morphs.map(|(from, to)| from.lerp(*to, share)).collect(),
        }
    }
}

impl Placed {
    /// Returns what is a share of the way from here to another place.
    pub(crate) fn toward(&self, other: &Self, share: f32) -> Self {
        Placed {
            place: self.place.lerp(other.place, share),
            turn: self.turn.slerp(other.turn, share).normalize(),
        }
    }

    /// Returns this place after a share of a movement.
    fn plus(&self, movement: &Self, share: f32) -> Self {
        let turned = Placed {
            place: self.place + movement.place,
            turn: self.turn * movement.turn,
        };
        self.toward(&turned, share)
    }
}

impl Blended {
    /// Puts another pose on top of this one.
    pub(super) fn under(self, above: Self, share: f32, mask: Option<Mask>, adds: bool) -> Self {
        Blended::Both(Box::new(Cover {
            below: self,
            above,
            share,
            mask,
            adds,
        }))
    }

    /// Calculates the pose.
    pub(super) fn pose(&self, animations: &Animations) -> Pose {
        let graph = &animations.graph;
        let still = || Pose::from(vec![Placed::default(); graph.parents.len()]);
        match self {
            Blended::Zero => still(),
            Blended::Clip { clip, share } => {
                let clip = animations.clip(*clip);
                clip.map_or_else(still, |clip| clip.pose(*share))
            }
            Blended::Held(pose) => Pose::clone(pose),
            Blended::Both(cover) => cover.pose(animations),
            Blended::Aimed {
                below,
                node,
                pitch,
                yaw,
                weight,
            } => {
                let mut pose = below.pose(animations);
                if let Node::Aim(aim) = &graph.nodes[*node] {
                    aim.turn(graph, &mut pose.bones, [*yaw, *pitch], *weight);
                }
                pose
            }
        }
    }
}

impl Cover {
    fn pose(&self, animations: &Animations) -> Pose {
        let mut pose = self.below.pose(animations);
        let above = self.above.pose(animations);
        for (bone, (below, above)) in pose.bones.iter_mut().zip(&above.bones).enumerate() {
            let own = self.mask.as_ref().and_then(|mask| mask.get(bone));
            let share = self.share * own.copied().unwrap_or(1.0);
            if share == 0.0 {
                continue;
            }
            *below = match self.adds {
                true => below.plus(above, share),
                false => below.toward(above, share),
            };
        }
        // No mask has a share for morphs.
        let count = pose.morphs.len().max(above.morphs.len());
        pose.morphs.resize(count, 0.0);
        let others = above.morphs.iter().copied().chain(iter::repeat(0.0));
        for (below, above) in pose.morphs.iter_mut().zip(others) {
            *below = match self.adds {
                true => *below + above * self.share,
                false => below.lerp(above, self.share),
            };
        }
        pose
    }
}

impl Aim {
    /// Turns the bones to where something aims, as the engine of the game does it.
    ///
    /// The angles are in degrees, with a positive yaw to the left and a positive pitch down.
    fn turn(&self, graph: &Graph, pose: &mut [Placed], [yaw, pitch]: [f32; 2], weight: f32) {
        let (reference, ahead) = self.seen_from;
        let ahead = turn_of(graph, pose, reference) * ahead;
        let way = ahead.inverse() * way(yaw, pitch);
        let [most_yaw, most_pitch] = self.limits;
        let yaw = way.y.atan2(way.x).to_degrees();
        let pitch = (-way.z).atan2(way.truncate().length()).to_degrees();
        let yaw = yaw.clamp(-most_yaw, most_yaw) * weight;
        let pitch = pitch.clamp(-most_pitch, most_pitch) * weight;
        let turn = ahead * arc(self::way(yaw, pitch)) * ahead.inverse();
        let mut done = 0.0;
        // The bone closest to the root turns first, and takes the others with it.
        for (bone, share) in self.bones.iter().rev() {
            let now = turn_of(graph, pose, *bone);
            let own = (share - done).clamp(0.0, 1.0);
            done = *share;
            let turned = now.slerp(turn * now, own);
            let parent = graph.parents[*bone];
            let parent = parent.map_or(Quat::IDENTITY, |parent| turn_of(graph, pose, parent));
            pose[*bone].turn = (parent.inverse() * turned).normalize();
        }
    }
}

/// Returns how a bone is turned, seen from the whole body.
fn turn_of(graph: &Graph, pose: &[Placed], bone: usize) -> Quat {
    let mut turn = pose[bone].turn;
    let mut above = graph.parents[bone];
    while let Some(bone) = above {
        turn = pose[bone].turn * turn;
        above = graph.parents[bone];
    }
    turn
}

/// Returns the direction of two angles in degrees.
fn way(yaw: f32, pitch: f32) -> Vec3 {
    let turn = Quat::from_euler(EulerRot::ZYX, yaw.to_radians(), pitch.to_radians(), 0.0);
    turn * Vec3::X
}

/// Returns the shortest turn from ahead to a direction.
fn arc(way: Vec3) -> Quat {
    Quat::from_rotation_arc(Vec3::X, way.normalize())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::animation::graph::tests::read;

    /// Is a body whose arm looks ahead, on a root that is turned.
    fn aimed(weight: f32, [yaw, pitch]: [f32; 2]) -> Vec3 {
        let nodes = [
            json!({ "_class": "CConstFloatNode", "m_value": 0.0 }),
            json!({ "_class": "CZeroPoseNode" }),
            json!({
                "_class": "CLookAtChainNode", "m_childNodeIdx": 1,
                "m_pitchNodeIdx": 0, "m_yawNodeIdx": 0, "m_weightNodeIdx": 0,
                "m_referenceBoneID": "root", "m_referenceRotation": [0.0, 0.0, 0.0, 1.0],
                "m_boneIDs": ["arm", "root"], "m_weights": [1.0, 0.25],
                "m_yawLimit": 60.0, "m_pitchLimit": 30.0,
            }),
        ];
        let graph = read(&[], &nodes, &mut Vec::new()).unwrap();
        let Node::Aim(aim) = &graph.nodes[2] else {
            panic!("{:?} does not aim", graph.nodes[2]);
        };
        let mut pose = vec![Placed::default(); 2];
        aim.turn(&graph, &mut pose, [yaw, pitch], weight);
        let share = pose[0].turn.angle_between(Quat::IDENTITY)
            / turn_of(&graph, &pose, 1).angle_between(Quat::IDENTITY);
        assert!(
            (share - 0.25).abs() < 1e-3,
            "the root has {share} of the turn"
        );
        turn_of(&graph, &pose, 1) * Vec3::X
    }

    #[test]
    fn a_chain_of_bones_turns_to_the_aim_within_its_limits() {
        for (weight, angles, expected) in [
            (1.0, [40.0, -20.0], [40.0, -20.0]),
            (0.5, [40.0, 0.0], [20.0, 0.0]),
            (1.0, [90.0, 0.0], [60.0, 0.0]),
            (1.0, [0.0, 80.0], [0.0, 30.0]),
        ] {
            let (found, expected) = (aimed(weight, angles), way(expected[0], expected[1]));
            assert!(
                found.abs_diff_eq(expected, 1e-3),
                "{found} is not {expected}"
            );
        }
    }

    #[test]
    fn a_mask_says_which_bones_follow() {
        let placed = |z: f32| Placed {
            place: Vec3::Z * z,
            turn: Quat::IDENTITY,
        };
        let held = |z: f32| {
            let morphs = vec![z];
            let bones = vec![placed(z); 2];
            Blended::Held(Pose { bones, morphs }.into())
        };
        let animations = Animations {
            graph: read(
                &[],
                &[json!({ "_class": "CZeroPoseNode" })],
                &mut Vec::new(),
            )
            .unwrap(),
            clips: Vec::new(),
        };
        for (adds, expected) in [(false, [2.0, 3.0]), (true, [2.0, 4.0])] {
            let mask = Some([0.0, 0.5].into());
            let pose = held(2.0)
                .under(held(4.0), 1.0, mask, adds)
                .pose(&animations);
            assert_eq!(pose.bones, expected.map(placed));
            // Morphs follow completely.
            assert_eq!(pose.morphs, [if adds { 6.0 } else { 4.0 }]);
        }
    }
}
