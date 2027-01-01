//! Makes up animations for tests, also those of other crates.

use std::f32::consts::FRAC_PI_2;

use glam::Quat;

use super::Animations;
use super::clip::Clip;
use super::graph::{Comparison, Exit, Fade, Graph, Node, State, Stay, Value};
use super::pose::{Placed, Pose};
use crate::model::bones::Bone;

impl Animations {
    /// Returns animations for a body with these bones, which stands still at first.
    ///
    /// The signal `action` with `WAVE` turns its last bone to the left by 90 degrees within a second.
    /// It turns back once `move_speed` is more than 1, and both take no time to begin.
    #[must_use]
    pub fn sample(body: &[Bone]) -> Self {
        let rest: Vec<Placed> = body
            .iter()
            .map(|bone| Placed {
                place: bone.place,
                turn: bone.turn,
            })
            .collect();
        let mut turned = rest.clone();
        if let Some(last) = turned.last_mut() {
            last.turn *= Quat::from_rotation_z(FRAC_PI_2);
        }
        let clip = |clip| Node::Clip {
            clip,
            loops: false,
            speed: 1.0,
            backward: None,
        };
        let state = |pose| {
            Node::State(State {
                pose: Some(pose),
                weight: None,
                mask: None,
                is_off: false,
                at_start: Vec::new(),
                meanwhile: Vec::new(),
                at_end: Vec::new(),
                near_end: Vec::new(),
            })
        };
        let stay = |state, condition, to| Stay {
            state,
            entry: None,
            exits: vec![Exit {
                condition,
                to,
                is_forced: false,
                fade: Fade {
                    seconds: 0.0,
                    is_smooth: false,
                    skipped: 0.0,
                },
            }],
        };
        let nodes = vec![
            Node::Fixed(Value::Name("".into())),
            Node::Fixed(Value::Number(0.0)),
            Node::Named {
                input: 0,
                names: vec!["WAVE".to_owned()],
                is_wanted: true,
            },
            Node::Compared {
                input: 1,
                than: 1.0,
                how: Comparison::More,
            },
            clip(0),
            clip(1),
            state(4),
            state(5),
            Node::Machine {
                states: vec![stay(6, 2, 1), stay(7, 3, 0)],
                first: 0,
            },
        ];
        let [rest, turned] = [rest, turned].map(Pose::from);
        let still = Clip::new(1.0, vec![rest.clone(), rest.clone()]);
        Animations {
            graph: Graph {
                root: nodes.len() - 1,
                nodes,
                parameters: ["action", "move_speed"].map(str::to_owned).into(),
                parents: body.iter().map(|bone| bone.parent).collect(),
            },
            clips: vec![Some(still), Some(Clip::new(1.0, vec![rest, turned]))],
        }
    }
}
