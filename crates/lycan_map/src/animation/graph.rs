//! Reads the graph that says which animations play, and what is added on top of others.
//!
//! The game calls its form `AnimGraph 2`.
//! Some of its nodes are values, and the others are poses.

use std::iter;
use std::sync::Arc;

use glam::{Mat2, Quat, Vec2, Vec3};
use heatel::kv3::Value as Data;

use super::{Pose, Skeleton};
use crate::error::Error;
use crate::json;
use crate::kv3::{float, list, number, numbers, real};
use crate::model::bones::{Bone, find};

/// Is how many nodes may hang on each other, which is far more than in the game.
const DEEPEST: usize = 100;
/// Is the bit of a fade whose target starts later than at its beginning.
const STARTS_LATER: u64 = 256;
/// Is the number of the easing that takes no time.
const NO_EASING: usize = 22;

/// Has the share by which each bone of the body follows.
pub(super) type Mask = Arc<[f32]>;

/// Says which animations play for which values.
#[derive(Clone, Debug)]
pub(super) struct Graph {
    /// Is the number of the node that has the whole pose.
    pub(super) root: usize,
    pub(super) nodes: Vec<Node>,
    /// Are the names of the values that the game sets, each of which is the node with its number.
    pub(super) parameters: Vec<String>,
    /// Are the numbers of the bones on which those of the body hang.
    pub(super) parents: Vec<Option<usize>>,
}

/// Is what a node of the graph has while it is played, unless it is a pose.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// Is either true or false.
    Flag(bool),
    /// Is a number, such as a speed.
    Number(f32),
    /// Is the name of a choice, such as `WAVE`.
    Name(Arc<str>),
    /// Is a direction.
    Way(Vec3),
}

/// Is a part of the graph, which has a value or a pose.
#[derive(Clone, Debug)]
pub(super) enum Node {
    /// Has a value that never changes, or that of a parameter which nobody set.
    Fixed(Value),
    Not(usize),
    All(Vec<usize>),
    Any(Vec<usize>),
    /// Says whether a name is one of these.
    Named {
        input: usize,
        names: Vec<String>,
        is_wanted: bool,
    },
    Compared {
        input: usize,
        than: f32,
        how: Comparison,
    },
    /// Says whether a state is over, or will be within these seconds.
    Over {
        state: usize,
        early: f32,
    },
    /// Says how far a state is.
    Timed {
        state: usize,
        than: f32,
        how: Comparison,
        measure: Measure,
    },
    /// Says whether one of these events happened.
    Happened(Vec<String>),
    /// Follows a number without jumps.
    Spring {
        input: usize,
        hertz: f32,
        /// Is 1 if it never swings over, and less if it does.
        damping: f32,
    },
    /// Keeps a number between two others.
    Clamped {
        input: usize,
        least: f32,
        most: f32,
    },
    /// Takes the same time for each way to a new number.
    Eased {
        input: usize,
        seconds: f32,
        easing: Easing,
    },
    /// Is the number of the first condition that is met, with the condition first.
    Picked {
        options: Vec<(usize, f32)>,
        otherwise: f32,
    },
    Math {
        kind: Operation,
        input: usize,
        other: Side,
        is_absolute: bool,
        is_negated: bool,
    },
    /// Is an angle of a direction in degrees.
    Angle {
        input: usize,
        axis: Axis,
    },
    Mask(Mask),
    /// Goes from one mask to another.
    Switch {
        input: usize,
        on: usize,
        off: usize,
        seconds: f32,
    },
    /// Plays an animation.
    Clip {
        clip: usize,
        loops: bool,
        speed: f32,
        /// Says whether it plays from its end to its start.
        backward: Option<usize>,
    },
    /// Is a pose of an animation that does not play.
    Still {
        clip: usize,
        share: Side,
    },
    /// Is the pose in which the body was modeled.
    Rest(Arc<Pose>),
    /// Moves no bone, so that nothing is added.
    Zero,
    /// Mixes two neighbors of a row by a number.
    Row {
        by: usize,
        spans: Vec<Span>,
        inputs: Vec<usize>,
        loops: bool,
    },
    /// Mixes the corners of a triangle by two numbers.
    Plane {
        by: [usize; 2],
        triangles: Vec<Triangle>,
        inputs: Vec<usize>,
        loops: bool,
    },
    /// Picks the first pose whose condition is met when it starts, with the condition first.
    Choice(Vec<(usize, usize)>),
    State(State),
    /// Is in one of its states at a time.
    Machine {
        states: Vec<Stay>,
        /// Is the state in which it starts, unless another one has a condition that is met.
        first: usize,
    },
    /// Puts poses on top of another one.
    Layers {
        base: usize,
        layers: Vec<Layer>,
    },
    Aim(Aim),
    /// Is a node that lycan does not know, which leaves the pose below it as it is.
    Passed(Option<usize>),
}

/// Is a number that may come from another node.
#[derive(Clone, Copy, Debug)]
pub(super) enum Side {
    Node(usize),
    Number(f32),
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Operation {
    Add,
    Subtract,
    Multiply,
    Divide,
}

/// Says how fast something starts and ends.
#[derive(Clone, Copy, Debug)]
pub(super) enum Easing {
    Linear,
    SlowStart,
    SlowEnd,
    SlowEnds,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Comparison {
    Least,
    Most,
    More,
    Less,
    Near(f32),
}

/// Says what counts for how far a state is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Measure {
    /// Is the share of its animation.
    Share,
    /// Are the seconds of its animation.
    Played,
    /// Are the seconds since it began.
    Since,
}

/// Is an angle of a direction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Axis {
    Sideways,
    Up,
}

/// Is a part of a row between two poses.
#[derive(Clone, Copy, Debug)]
pub(super) struct Span {
    pub(super) poses: [usize; 2],
    pub(super) from: f32,
    pub(super) to: f32,
}

/// Is a triangle between three poses.
#[derive(Clone, Copy, Debug)]
pub(super) struct Triangle {
    pub(super) poses: [usize; 3],
    pub(super) origin: Vec2,
    /// Turns the way from its origin into the shares of its other two corners.
    pub(super) shares: Mat2,
}

/// Is a state of a machine.
#[derive(Clone, Debug)]
pub(super) struct State {
    /// Is its pose, without which it changes nothing.
    pub(super) pose: Option<usize>,
    pub(super) weight: Option<usize>,
    pub(super) mask: Option<usize>,
    /// Says whether what is below stays as it is.
    pub(super) is_off: bool,
    pub(super) at_start: Vec<String>,
    pub(super) meanwhile: Vec<String>,
    pub(super) at_end: Vec<String>,
    /// Are events that happen when only so many seconds are left.
    pub(super) near_end: Vec<(String, f32)>,
}

/// Says how a machine leaves a state.
#[derive(Clone, Debug)]
pub(super) struct Stay {
    pub(super) state: usize,
    /// Is what has to be true to start with this state.
    pub(super) entry: Option<usize>,
    pub(super) exits: Vec<Exit>,
}

/// Leads from one state to another.
#[derive(Clone, Copy, Debug)]
pub(super) struct Exit {
    pub(super) condition: usize,
    pub(super) to: usize,
    /// Says whether it can lead to a state that still fades out.
    pub(super) is_forced: bool,
    pub(super) fade: Fade,
}

/// Says how one state becomes another.
#[derive(Clone, Copy, Debug)]
pub(super) struct Fade {
    pub(super) seconds: f32,
    /// Says whether it starts and ends slowly.
    pub(super) is_smooth: bool,
    /// Are the seconds that the new state leaves out at its beginning.
    pub(super) skipped: f32,
}

/// Is a pose on top of others.
#[derive(Clone, Copy, Debug)]
pub(super) struct Layer {
    pub(super) pose: usize,
    pub(super) weight: Option<usize>,
    pub(super) mask: Option<usize>,
    /// Says whether it is added instead of replacing what is below.
    pub(super) adds: bool,
}

/// Turns a chain of bones to where something aims.
#[derive(Clone, Debug)]
pub(super) struct Aim {
    pub(super) pose: usize,
    pub(super) pitch: usize,
    pub(super) yaw: usize,
    pub(super) weight: usize,
    /// Is the bone from which the angles are seen, and how it is turned when it looks ahead.
    pub(super) seen_from: (usize, Quat),
    /// Are the bones with the share of the way that they have turned, from the outermost one on.
    pub(super) bones: Vec<(usize, f32)>,
    /// Is the most that it turns sideways and up, in degrees.
    pub(super) limits: [f32; 2],
}

/// Is a node in a file.
struct Fields<'a> {
    node: &'a Data,
    all: &'a [Data],
    clips: usize,
    body: &'a [Bone],
    skeleton: &'a Skeleton,
}

impl Graph {
    /// Reads the graph for a body with these bones, and as many animations.
    pub(super) fn read(
        data: &Data,
        body: &[Bone],
        skeleton: &Skeleton,
        clips: usize,
        problems: &mut Vec<String>,
    ) -> Result<Self, Error> {
        let data = data
            .get("m_graphDefinition")
            .ok_or(Error::Missing("graph"))?;
        let all = list(data, "m_nodeDefinitions");
        let mut nodes = Vec::with_capacity(all.len());
        for (i, node) in all.iter().enumerate() {
            let fields = Fields {
                node,
                all,
                clips,
                body,
                skeleton,
            };
            nodes.push(fields.node().unwrap_or_else(|e| {
                let kind = fields.text("_class").unwrap_or_default();
                problems.push(format!("animation graph: node {i} ({kind}): {e}"));
                let below = ["m_childNodeIdx", "m_baseNodeIdx"].into_iter();
                Node::Passed(below.filter_map(|name| fields.index(name)).next())
            }));
        }
        let parameters = list(data, "m_controlParameterIDs").iter();
        let parameters = parameters.map(|name| name.as_str().unwrap_or_default().to_owned());
        let graph = Graph {
            root: number(data, "m_rootNodeIdx").unwrap_or(usize::MAX),
            nodes,
            parameters: parameters.collect(),
            parents: body.iter().map(|bone| bone.parent).collect(),
        };
        if graph.root >= graph.nodes.len() || graph.parameters.len() > graph.nodes.len() {
            return Err(Error::Missing("node"));
        }
        graph.check()?;
        Ok(graph)
    }

    /// Fails if nodes hang on each other without end, or if two of them share a pose.
    fn check(&self) -> Result<(), Error> {
        let mut heights = vec![0; self.nodes.len()];
        for node in 0..self.nodes.len() {
            self.height(node, DEEPEST, &mut heights)?;
        }
        let mut is_used = vec![false; self.nodes.len()];
        for pose in self.nodes.iter().flat_map(Node::poses) {
            if is_used[pose] {
                return Err(Error::Unknown("graph"));
            }
            is_used[pose] = true;
        }
        Ok(())
    }

    /// Returns how many nodes are at most in a row below one, and this one itself.
    fn height(&self, node: usize, left: usize, heights: &mut [usize]) -> Result<usize, Error> {
        if left < heights[node] || left == 0 {
            return Err(Error::Unknown("graph"));
        }
        if heights[node] == 0 {
            let mut height = 1;
            let below = &self.nodes[node];
            for below in below.poses().into_iter().chain(below.values()) {
                height = height.max(self.height(below, left - 1, heights)? + 1);
            }
            heights[node] = height;
        }
        Ok(heights[node])
    }
}

impl Node {
    /// Returns all nodes whose poses it needs.
    pub(super) fn poses(&self) -> Vec<usize> {
        match self {
            Node::Row { inputs, .. } | Node::Plane { inputs, .. } => inputs.clone(),
            Node::Choice(options) => options.iter().map(|(_, pose)| *pose).collect(),
            Node::State(state) => state.pose.into_iter().collect(),
            Node::Machine { states, .. } => states.iter().map(|stay| stay.state).collect(),
            Node::Layers { base, layers } => {
                let layers = layers.iter().map(|layer| layer.pose);
                iter::once(*base).chain(layers).collect()
            }
            Node::Aim(aim) => vec![aim.pose],
            Node::Passed(pose) => pose.iter().copied().collect(),
            _ => Vec::new(),
        }
    }

    /// Returns all nodes whose values it needs.
    fn values(&self) -> Vec<usize> {
        match self {
            Node::Not(input)
            | Node::Named { input, .. }
            | Node::Compared { input, .. }
            | Node::Spring { input, .. }
            | Node::Clamped { input, .. }
            | Node::Eased { input, .. }
            | Node::Angle { input, .. } => vec![*input],
            Node::All(inputs) | Node::Any(inputs) => inputs.clone(),
            Node::Switch { input, on, off, .. } => vec![*input, *on, *off],
            Node::Picked { options, .. } => {
                options.iter().map(|(condition, _)| *condition).collect()
            }
            Node::Math { input, other, .. } => iter::once(*input).chain(other.node()).collect(),
            Node::Clip { backward, .. } => backward.iter().copied().collect(),
            Node::Still { share, .. } => share.node().into_iter().collect(),
            Node::Row { by, .. } => vec![*by],
            Node::Plane { by, .. } => by.to_vec(),
            Node::Choice(options) => options.iter().map(|(condition, _)| *condition).collect(),
            Node::State(state) => state.weight.into_iter().chain(state.mask).collect(),
            Node::Machine { states, .. } => {
                let exits = states.iter().flat_map(|stay| &stay.exits);
                let entries = states.iter().filter_map(|stay| stay.entry);
                exits.map(|exit| exit.condition).chain(entries).collect()
            }
            Node::Layers { layers, .. } => {
                let layers = layers.iter();
                layers
                    .flat_map(|layer| layer.weight.into_iter().chain(layer.mask))
                    .collect()
            }
            Node::Aim(aim) => vec![aim.pitch, aim.yaw, aim.weight],
            _ => Vec::new(),
        }
    }
}

impl Side {
    fn node(self) -> Option<usize> {
        match self {
            Side::Node(node) => Some(node),
            Side::Number(_) => None,
        }
    }
}

impl Easing {
    /// Returns how far something is after a share of its time.
    pub(super) fn at(self, share: f32) -> f32 {
        match self {
            Easing::Linear => share,
            Easing::SlowStart => share * share,
            Easing::SlowEnd => share * (2.0 - share),
            Easing::SlowEnds if share < 0.5 => 2.0 * share * share,
            Easing::SlowEnds => 1.0 - 2.0 * (1.0 - share).powi(2),
        }
    }
}

impl Fields<'_> {
    fn node(&self) -> Result<Node, Error> {
        match self.text("_class")? {
            "CControlParameterFloatNode" => self.fixed("m_defaultValue", number_of),
            "CControlParameterBoolNode" => self.fixed("m_defaultValue", flag_of),
            "CControlParameterIDNode" => self.fixed("m_defaultValue", name_of),
            "CControlParameterVectorNode" => self.fixed("m_defaultValue", way_of),
            "CConstFloatNode" => self.fixed("m_value", number_of),
            "CConstBoolNode" => self.fixed("m_value", flag_of),
            // The exits of machines read it, and it does nothing on its own.
            "CTransitionNode" => Ok(Node::Passed(None)),
            "CNotNode" => Ok(Node::Not(self.input("m_inputValueNodeIdx")?)),
            "CAndNode" => Ok(Node::All(self.inputs("m_conditionNodeIndices")?)),
            "COrNode" => Ok(Node::Any(self.inputs("m_conditionNodeIndices")?)),
            "CIDComparisonNode" => Ok(Node::Named {
                input: self.input("m_inputValueNodeIdx")?,
                names: texts(list(self.node, "m_comparisionIDs")),
                is_wanted: number(self.node, "m_comparison") == Some(0),
            }),
            "CFloatComparisonNode" => self.compared(),
            "CStateCompletedConditionNode" => Ok(Node::Over {
                state: self.input("m_sourceStateNodeIdx")?,
                early: self.float("m_transitionDuration")?,
            }),
            "CTimeConditionNode" => self.timed(),
            "CGraphEventConditionNode" => {
                let events = list(self.node, "m_conditions").iter();
                let events = events.filter_map(|event| event.get("m_eventID")?.as_str());
                Ok(Node::Happened(events.map(str::to_owned).collect()))
            }
            "CVectorInfoNode" => Ok(Node::Angle {
                input: self.input("m_inputValueNodeIdx")?,
                axis: match number(self.node, "m_desiredInfo") {
                    Some(4) => Axis::Sideways,
                    Some(5) => Axis::Up,
                    _ => return Err(Error::Unknown("angle")),
                },
            }),
            "CBoneMaskNode" => {
                let name = self.text("m_boneMaskID")?;
                let mut masks = self.skeleton.masks.iter();
                let mask = masks.find(|(mask, _)| mask == name);
                let (_, mask) = mask.ok_or(Error::Missing("mask"))?;
                Ok(Node::Mask(Arc::clone(mask)))
            }
            "CFixedWeightBoneMaskNode" => {
                let share = self.float("m_boneWeight")?;
                Ok(Node::Mask(vec![share; self.body.len()].into()))
            }
            "CBoneMaskSwitchNode" => Ok(Node::Switch {
                input: self.input("m_switchValueNodeIdx")?,
                on: self.input("m_trueMaskNodeIdx")?,
                off: self.input("m_falseMaskNodeIdx")?,
                seconds: self.float("m_blendTime")?,
            }),
            _ => self.calculated(),
        }
    }

    /// Reads a node that works out a number from others.
    fn calculated(&self) -> Result<Node, Error> {
        match self.text("_class")? {
            "CFloatSpringNode" => Ok(Node::Spring {
                input: self.input("m_inputValueNodeIdx")?,
                hertz: self.float("m_hertz")?.max(0.0),
                damping: self.float("m_dampingRatio")?.clamp(0.0, 1.0),
            }),
            "CFloatClampNode" => Ok(Node::Clamped {
                input: self.input("m_inputValueNodeIdx")?,
                least: self.float("m_clampMin")?,
                most: self.float("m_clampMax")?,
            }),
            "CFloatEaseNode" => Ok(Node::Eased {
                input: self.input("m_inputValueNodeIdx")?,
                seconds: self.float("m_easeTime")?,
                easing: match number(self.node, "m_easingOp") {
                    Some(0) => Easing::Linear,
                    Some(1) => Easing::SlowStart,
                    Some(2) => Easing::SlowEnd,
                    Some(3) => Easing::SlowEnds,
                    _ => return Err(Error::Unknown("easing")),
                },
            }),
            "CFloatSelectorNode" => {
                let conditions = self.inputs("m_conditionNodeIndices")?;
                let values = list(self.node, "m_values").iter().filter_map(real);
                let options: Vec<_> = conditions.iter().copied().zip(values).collect();
                // All of them jump at once in the game.
                let jumps = number(self.node, "m_easingOp") == Some(NO_EASING);
                match jumps && options.len() == conditions.len() {
                    true => Ok(Node::Picked {
                        options,
                        otherwise: self.float("m_defaultValue")?,
                    }),
                    false => Err(Error::Unknown("easing")),
                }
            }
            "CFloatMathNode" => Ok(Node::Math {
                kind: match number(self.node, "m_operator") {
                    Some(0) => Operation::Add,
                    Some(1) => Operation::Subtract,
                    Some(2) => Operation::Multiply,
                    Some(3) => Operation::Divide,
                    _ => return Err(Error::Unknown("operator")),
                },
                input: self.input("m_inputValueNodeIdxA")?,
                other: match self.index("m_inputValueNodeIdxB") {
                    Some(node) => Side::Node(node),
                    None => Side::Number(self.float("m_valueB")?),
                },
                is_absolute: self.is("m_returnAbsoluteResult"),
                is_negated: self.is("m_returnNegatedResult"),
            }),
            _ => self.pose(),
        }
    }

    fn pose(&self) -> Result<Node, Error> {
        match self.text("_class")? {
            "CClipNode" => Ok(Node::Clip {
                clip: self.clip()?,
                loops: self.is("m_allowLooping"),
                speed: self.float("m_speedMultiplier")?,
                backward: self.index("m_playInReverseValueNodeIdx"),
            }),
            "CAnimationPoseNode" => self.still(),
            "CReferencePoseNode" => Ok(Node::Rest(Arc::new(self.skeleton.rest.clone().into()))),
            "CZeroPoseNode" => Ok(Node::Zero),
            "CBlend1DNode" => self.row(),
            "CBlend2DNode" => self.plane(),
            "CSelectorNode" => {
                let options = self.inputs("m_optionNodeIndices")?;
                let conditions = self.inputs("m_conditionNodeIndices")?;
                match options.len() == conditions.len() && !options.is_empty() {
                    true => Ok(Node::Choice(conditions.into_iter().zip(options).collect())),
                    false => Err(Error::Missing("option")),
                }
            }
            "CStateNode" => Ok(Node::State(self.state())),
            "CStateMachineNode" => self.machine(),
            "CLayerBlendNode" => {
                let layers = list(self.node, "m_layerDefinitions").iter().map(|layer| {
                    Some(Layer {
                        pose: self.index_in(layer, "m_inputNodeIdx")?,
                        weight: self.index_in(layer, "m_weightValueNodeIdx"),
                        mask: self.index_in(layer, "m_boneMaskValueNodeIdx"),
                        adds: match number(layer, "m_blendMode")? {
                            0 => false,
                            1 => true,
                            _ => return None,
                        },
                    })
                });
                Ok(Node::Layers {
                    base: self.input("m_baseNodeIdx")?,
                    layers: layers
                        .collect::<Option<_>>()
                        .ok_or(Error::Unknown("layer"))?,
                })
            }
            "CLookAtChainNode" => self.aim(),
            _ => Err(Error::Unknown("node")),
        }
    }

    fn still(&self) -> Result<Node, Error> {
        let clip = self.clip()?;
        if let Some(node) = self.index("m_poseTimeValueNodeIdx") {
            let range = self.node.get("m_inputTimeRemapRange");
            let range =
                range.and_then(|range| Some([float(range, "m_begin")?, float(range, "m_end")?]));
            // Every animation of the game leaves the time as it is.
            return match range {
                Some([0.0, 1.0]) => Ok(Node::Still {
                    clip,
                    share: Side::Node(node),
                }),
                _ => Err(Error::Unknown("time")),
            };
        }
        let share = self.float("m_userSpecifiedTime")?;
        // The first frame is the only one that the game asks for by its number.
        match self.is("m_useFramesAsInput") && share != 0.0 {
            true => Err(Error::Unknown("frame")),
            false => Ok(Node::Still {
                clip,
                share: Side::Number(share),
            }),
        }
    }

    fn compared(&self) -> Result<Node, Error> {
        Ok(Node::Compared {
            input: self.input("m_inputValueNodeIdx")?,
            than: self.float("m_comparisonValue")?,
            how: match number(self.node, "m_comparison") {
                Some(0) => Comparison::Least,
                Some(1) => Comparison::Most,
                Some(2) => Comparison::Near(self.float("m_epsilon")?),
                Some(3) => Comparison::More,
                Some(4) => Comparison::Less,
                _ => return Err(Error::Unknown("comparison")),
            },
        })
    }

    fn timed(&self) -> Result<Node, Error> {
        Ok(Node::Timed {
            state: self.input("m_sourceStateNodeIdx")?,
            than: self.float("m_comparand")?,
            measure: match number(self.node, "m_type") {
                Some(0 | 1) => Measure::Share,
                Some(2) => Measure::Played,
                Some(3) => Measure::Since,
                _ => return Err(Error::Unknown("time")),
            },
            // Times count their comparisons in another order than numbers.
            how: match number(self.node, "m_operator") {
                Some(0) => Comparison::Less,
                Some(1) => Comparison::Most,
                Some(2) => Comparison::More,
                Some(3) => Comparison::Least,
                _ => return Err(Error::Unknown("comparison")),
            },
        })
    }

    fn row(&self) -> Result<Node, Error> {
        let inputs = self.inputs("m_sourceNodeIndices")?;
        let spans = list(self.node, "m_blendRanges").iter().map(|span| {
            let pose = |name| number(span, name).filter(|pose| *pose < inputs.len());
            Some(Span {
                poses: [pose("m_inputIdx0")?, pose("m_inputIdx1")?],
                from: float(span, "m_paramRangeStart")?,
                to: float(span, "m_paramRangeEnd")?,
            })
        });
        let spans: Option<Vec<_>> = spans.collect();
        Ok(Node::Row {
            by: self.input("m_parameterValueNodeIdx")?,
            spans: spans
                .filter(|spans| !spans.is_empty())
                .ok_or(Error::Missing("span"))?,
            loops: self.is("m_allowLooping"),
            inputs,
        })
    }

    fn plane(&self) -> Result<Node, Error> {
        let inputs = self.inputs("m_sourceNodeIndices")?;
        let places = list(self.node, "m_values").iter();
        let places: Vec<Vec2> = places
            .filter_map(|place| Some(numbers(place)?.into()))
            .collect();
        let corners = list(self.node, "m_indices").as_chunks::<3>().0.iter();
        let triangles = corners.filter_map(|corners| {
            let corner = |i: usize| usize::try_from(corners[i].as_u64()?).ok();
            let poses = [corner(0)?, corner(1)?, corner(2)?];
            if poses.iter().any(|pose| *pose >= inputs.len()) {
                return None;
            }
            let [origin, x, y] = poses.map(|pose| places.get(pose).copied().unwrap_or_default());
            let ways = Mat2::from_cols(x - origin, y - origin);
            // Corners in one line have no area to mix in.
            (ways.determinant().abs() > f32::EPSILON).then(|| Triangle {
                poses,
                origin,
                shares: ways.inverse(),
            })
        });
        let triangles: Vec<_> = triangles.collect();
        if triangles.is_empty() {
            return Err(Error::Missing("triangle"));
        }
        let by = ["m_inputParameterNodeIdx0", "m_inputParameterNodeIdx1"];
        Ok(Node::Plane {
            by: [self.input(by[0])?, self.input(by[1])?],
            triangles,
            loops: self.is("m_allowLooping"),
            inputs,
        })
    }

    fn state(&self) -> State {
        let events = |name| texts(list(self.node, name));
        let near_end = list(self.node, "m_timedRemainingEvents").iter();
        let near_end = near_end.filter_map(|event| {
            let name = event.get("m_ID")?.as_str()?;
            Some((name.to_owned(), float(event, "m_timeValue")?))
        });
        State {
            pose: self.index("m_childNodeIdx"),
            weight: self.index("m_layerWeightNodeIdx"),
            mask: self.index("m_layerBoneMaskNodeIdx"),
            is_off: self.is("m_isOffState"),
            at_start: events("m_entryEvents"),
            meanwhile: events("m_fullyInStateEvents"),
            at_end: events("m_exitEvents"),
            near_end: near_end.collect(),
        }
    }

    fn machine(&self) -> Result<Node, Error> {
        let all = list(self.node, "m_stateDefinition");
        let states = all.iter().map(|stay| {
            let exits = list(stay, "m_transitionDefinition").iter().map(|exit| {
                let fade = &self.all[self.index_in(exit, "m_transitionNodeIdx")?];
                let options = fade.get("m_transitionOptions").and_then(Data::as_u64);
                let starts_later = options.unwrap_or(0) & STARTS_LATER != 0;
                Some(Exit {
                    condition: self.index_in(exit, "m_conditionNodeIdx")?,
                    to: number(exit, "m_targetStateIdx").filter(|to| *to < all.len())?,
                    is_forced: is(exit, "m_canBeForced"),
                    fade: Fade {
                        seconds: float(fade, "m_duration")?,
                        is_smooth: number(fade, "m_blendWeightEasingOp") != Some(0),
                        skipped: float(fade, "m_timeOffset")
                            .filter(|_| starts_later)
                            .unwrap_or(0.0),
                    },
                })
            });
            Some(Stay {
                state: self.index_in(stay, "m_stateNodeIdx")?,
                entry: self.index_in(stay, "m_entryConditionNodeIdx"),
                exits: exits.collect::<Option<_>>()?,
            })
        });
        let states: Option<Vec<_>> = states.collect();
        let first = number(self.node, "m_defaultStateIndex").filter(|first| *first < all.len());
        Ok(Node::Machine {
            states: states.ok_or(Error::Unknown("state"))?,
            first: first.ok_or(Error::Missing("state"))?,
        })
    }

    fn aim(&self) -> Result<Node, Error> {
        let bone = |name: &Data| find(self.body, name).ok_or(Error::Missing("bone"));
        let missing = Error::Missing("reference");
        let reference = self.node.get("m_referenceBoneID").ok_or(missing)?;
        let turn = self.node.get("m_referenceRotation").and_then(numbers);
        let bones = list(self.node, "m_boneIDs").iter().map(bone);
        let shares = list(self.node, "m_weights").iter().filter_map(real);
        Ok(Node::Aim(Aim {
            pose: self.input("m_childNodeIdx")?,
            pitch: self.input("m_pitchNodeIdx")?,
            yaw: self.input("m_yawNodeIdx")?,
            weight: self.input("m_weightNodeIdx")?,
            seen_from: (
                bone(reference)?,
                json::turn(turn.ok_or(Error::Missing("rotation"))?),
            ),
            bones: bones
                .collect::<Result<Vec<_>, _>>()?
                .into_iter()
                .zip(shares)
                .collect(),
            limits: [
                self.float("m_yawLimit")?.abs(),
                self.float("m_pitchLimit")?.abs(),
            ],
        }))
    }

    fn fixed(&self, name: &str, read: fn(&Data) -> Option<Value>) -> Result<Node, Error> {
        let value = self.node.get(name).and_then(read);
        Ok(Node::Fixed(value.ok_or(Error::Missing("value"))?))
    }

    fn text(&self, name: &str) -> Result<&str, Error> {
        let text = self.node.get(name).and_then(Data::as_str);
        text.ok_or(Error::Missing("name"))
    }

    fn float(&self, name: &str) -> Result<f32, Error> {
        float(self.node, name).ok_or(Error::Missing("number"))
    }

    fn is(&self, name: &str) -> bool {
        is(self.node, name)
    }

    fn clip(&self) -> Result<usize, Error> {
        let clip = number(self.node, "m_dataSlotIdx").filter(|clip| *clip < self.clips);
        clip.ok_or(Error::Missing("animation"))
    }

    /// Returns the number of another node, which is less than zero for none.
    fn index(&self, name: &str) -> Option<usize> {
        self.index_in(self.node, name)
    }

    fn index_in(&self, object: &Data, name: &str) -> Option<usize> {
        number(object, name).filter(|index| *index < self.all.len())
    }

    /// Returns the number of a node that has to be there.
    fn input(&self, name: &str) -> Result<usize, Error> {
        self.index(name).ok_or(Error::Missing("input"))
    }

    fn inputs(&self, name: &str) -> Result<Vec<usize>, Error> {
        let inputs = list(self.node, name).iter().map(|index| {
            let index = usize::try_from(index.as_u64()?).ok()?;
            Some(index).filter(|index| *index < self.all.len())
        });
        let inputs: Option<Vec<_>> = inputs.collect();
        inputs.ok_or(Error::Missing("input"))
    }
}

fn is(object: &Data, name: &str) -> bool {
    object.get(name).and_then(Data::as_bool) == Some(true)
}

fn number_of(data: &Data) -> Option<Value> {
    real(data).map(Value::Number)
}

fn flag_of(data: &Data) -> Option<Value> {
    data.as_bool().map(Value::Flag)
}

fn name_of(data: &Data) -> Option<Value> {
    data.as_str().map(|name| Value::Name(name.into()))
}

fn way_of(data: &Data) -> Option<Value> {
    numbers(data).map(|way| Value::Way(Vec3::from_array(way)))
}

fn texts(list: &[Data]) -> Vec<String> {
    let texts = list.iter().filter_map(Data::as_str);
    texts.map(str::to_owned).collect()
}

#[cfg(test)]
pub(super) mod tests {
    use serde_json::{Value as Json, json};

    use super::*;
    use crate::kv3::{self, tests::write};
    use crate::resource::tests::Packing;

    /// Reads a graph with these nodes, whose last one has the whole pose.
    pub(in crate::animation) fn read(
        parameters: &[&str],
        nodes: &[Json],
        problems: &mut Vec<String>,
    ) -> Result<Graph, Error> {
        let data = json!({ "m_graphDefinition": {
            "m_rootNodeIdx": nodes.len() - 1, "m_nodeDefinitions": nodes,
            "m_controlParameterIDs": parameters,
        } });
        let data = kv3::read(&write(&data, Packing::Packed))?;
        let bone = |name: &str, parent| Bone {
            name: name.to_owned(),
            parent,
            place: Vec3::ZERO,
            turn: Quat::IDENTITY,
        };
        let body = [bone("root", None), bone("arm", Some(0))];
        let skeleton = Skeleton {
            bones: Vec::new(),
            rest: Vec::new(),
            morphs: Vec::new(),
            masks: vec![("arms".to_owned(), [0.0, 1.0].into())],
        };
        Graph::read(&data, &body, &skeleton, 9, problems)
    }

    fn sum(base: usize, layer: usize) -> Json {
        json!({ "_class": "CLayerBlendNode", "m_baseNodeIdx": base, "m_layerDefinitions": [
            { "m_inputNodeIdx": layer, "m_blendMode": 1 },
        ] })
    }

    #[test]
    fn rejects_nodes_that_hang_on_themselves_or_share_a_pose() {
        let zero = json!({ "_class": "CZeroPoseNode" });
        let problems = &mut Vec::new();
        let mut read = |nodes: &[Json]| read(&[], nodes, problems).is_ok();
        assert!(read(&[zero.clone(), zero.clone(), sum(0, 1)]));
        assert!(!read(&[zero.clone(), sum(0, 1)]));
        assert!(!read(&[zero.clone(), sum(0, 2), sum(1, 0)]));
        assert!(!read(&[zero, sum(0, 0)]));
        assert!(problems.is_empty());
    }

    #[test]
    fn rejects_nodes_in_a_row_without_end() {
        let not = |input| json!({ "_class": "CNotNode", "m_inputValueNodeIdx": input });
        let nodes: Vec<_> = (0..10_000).map(|i| not((i + 1) % 10_000)).collect();
        assert!(read(&[], &nodes, &mut Vec::new()).is_err());
        let nodes: Vec<_> = (0..10_000).map(|i| not(i - 1)).collect();
        assert!(read(&[], &nodes, &mut Vec::new()).is_err());
    }

    #[test]
    fn unknown_nodes_pass_on_what_is_below() {
        let nodes = [
            json!({ "_class": "CZeroPoseNode" }),
            json!({ "_class": "CNewNode", "m_childNodeIdx": 0 }),
            json!({ "_class": "CClipNode", "m_dataSlotIdx": 9 }),
            sum(1, 2),
        ];
        let mut problems = Vec::new();
        let graph = read(&[], &nodes, &mut problems).unwrap();
        assert!(matches!(graph.nodes[1], Node::Passed(Some(0))));
        assert!(matches!(graph.nodes[2], Node::Passed(None)));
        assert_eq!(
            problems,
            [
                "animation graph: node 1 (CNewNode): the node has an unknown form",
                "animation graph: node 2 (CClipNode): there is no animation",
            ]
        );
    }
}
