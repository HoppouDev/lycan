//! Plays the graph for one character.
//!
//! Everything here behaves like the engine of the game, down to the order in which nodes are asked.

use std::collections::HashSet;
use std::f32::consts::TAU;
use std::sync::Arc;

use glam::{Vec2, Vec3};

use super::graph::{
    Aim, Axis, Comparison, Exit, Fade, Layer, Mask, Measure, Node, State, Stay, Value,
};
use super::graph::{Easing, Operation, Side};
use super::pose::{Blended, Pose};
use super::{Animations, clip::Clip, clip::Event};

/// Is the least share of an animation that counts, because less can't be seen.
const LEAST: f32 = 1e-6;
/// Is how near to its target a number is there that moves over to it.
const NEAR: f32 = 0.01;

/// Is what one character does at a moment.
///
/// It only makes sense together with the [`Animations`] with which it was created.
#[derive(Clone, Debug, Default)]
pub struct Actor {
    /// Are the values of the parameters of the graph.
    values: Vec<Option<Value>>,
    /// Are those that only count for the next step.
    signals: Vec<(usize, Value)>,
    memories: Vec<Memory>,
    blended: Blended,
}

/// Is what a node remembers from step to step.
#[derive(Clone, Debug, Default)]
struct Memory {
    clock: Clock,
    /// Are the seconds since a state began, or since a number moves over to another one.
    since: f32,
    /// Is the state of a machine, or the pose that was picked.
    chosen: usize,
    fading: Option<Box<Fading>>,
    /// Is where a spring or a switch is, unless it still has to start.
    place: Option<f32>,
    speed: f32,
    /// Is between which numbers something moves over.
    way: [f32; 2],
    has_begun: bool,
}

/// Says how far something is that plays.
#[derive(Clone, Copy, Debug, Default)]
struct Clock {
    share: f32,
    /// Is how long the whole takes.
    seconds: f32,
}

/// Is a state of a machine that becomes another one.
#[derive(Clone, Debug)]
struct Fading {
    from: Source,
    to: usize,
    fade: Fade,
    share: f32,
}

/// Is what fades out.
#[derive(Clone, Debug)]
enum Source {
    State(usize),
    /// Was itself not over yet.
    Fading(Box<Fading>),
    /// Is a pose that no longer moves.
    Held(Shown),
}

/// Is the pose of a node, with how much it counts as a layer.
#[derive(Clone, Debug)]
struct Shown {
    pose: Option<Blended>,
    weight: f32,
    mask: Option<Mask>,
}

/// Is a step of an actor.
struct Step<'a> {
    animations: &'a Animations,
    values: &'a [Option<Value>],
    memories: &'a mut [Memory],
    seconds: f32,
    /// Are the values and masks that were already asked for, because springs may only move once.
    known: Vec<Option<Value>>,
    masks: Vec<Option<Mask>>,
    events: HashSet<&'a str>,
    /// Is what happened in the animations that can be seen.
    passed: Vec<Event>,
}

impl Actor {
    /// Creates someone who stands.
    #[must_use]
    pub fn new(animations: &Animations) -> Self {
        let graph = &animations.graph;
        Actor {
            values: vec![None; graph.parameters.len()],
            signals: Vec::new(),
            memories: vec![Memory::default(); graph.nodes.len()],
            blended: Blended::Zero,
        }
    }

    /// Sets a value until it gets another one, and does nothing if the graph has none with this name.
    pub fn set(&mut self, animations: &Animations, name: &str, value: Value) {
        if let Some(parameter) = animations.parameter(name) {
            self.values[parameter] = Some(value);
        }
    }

    /// Sets a value for the next step only.
    pub fn signal(&mut self, animations: &Animations, name: &str, value: Value) {
        if let Some(parameter) = animations.parameter(name) {
            self.signals.push((parameter, value));
        }
    }

    /// Goes on by some seconds, and returns what happened meanwhile.
    pub fn step(&mut self, animations: &Animations, seconds: f32) -> Vec<Event> {
        let mut before = Vec::with_capacity(self.signals.len());
        for (parameter, value) in self.signals.drain(..) {
            before.push((parameter, self.values[parameter].replace(value)));
        }
        let graph = &animations.graph;
        let is_new = !self.memories[graph.root].has_begun;
        let count = graph.nodes.len();
        let mut step = Step {
            animations,
            values: &self.values,
            memories: &mut self.memories,
            seconds,
            known: vec![None; count],
            masks: vec![None; count],
            events: HashSet::new(),
            passed: Vec::new(),
        };
        if is_new {
            step.begin(graph.root, 0.0);
            step.known.fill(None);
            step.masks.fill(None);
        }
        let shown = step.advance(graph.root, None);
        let passed = step.passed;
        self.blended = shown.pose.unwrap_or_default();
        for (parameter, value) in before.into_iter().rev() {
            self.values[parameter] = value;
        }
        passed
    }

    /// Returns where the bones of the body are.
    #[must_use]
    pub fn pose(&self, animations: &Animations) -> Pose {
        self.blended.pose(animations)
    }
}

impl Animations {
    fn parameter(&self, name: &str) -> Option<usize> {
        let mut names = self.graph.parameters.iter();
        names.position(|parameter| parameter == name)
    }

    /// Returns an animation, unless it is broken.
    pub(super) fn clip(&self, clip: usize) -> Option<&Clip> {
        self.clips.get(clip)?.as_ref()
    }
}

impl Shown {
    const NOTHING: Self = Shown {
        pose: None,
        weight: 1.0,
        mask: None,
    };

    fn full(pose: Blended) -> Self {
        Shown {
            pose: Some(pose),
            ..Self::NOTHING
        }
    }
}

impl Fading {
    /// Returns whether a state still fades out.
    fn has(&self, state: usize) -> bool {
        match &self.from {
            Source::State(from) => *from == state,
            Source::Fading(from) => from.has(state),
            Source::Held(_) => false,
        }
    }

    /// Returns how much of the new state can be seen.
    fn seen(&self) -> f32 {
        match self.fade.is_smooth {
            false => self.share,
            true if self.share < 0.5 => 2.0 * self.share * self.share,
            true => 1.0 - 2.0 * (1.0 - self.share).powi(2),
        }
    }
}

impl<'a> Step<'a> {
    fn node(&self, node: usize) -> &'a Node {
        &self.animations.graph.nodes[node]
    }

    /// Returns the value of a node, which stays the same for the whole step.
    fn value(&mut self, node: usize) -> Value {
        if let Some(value) = &self.known[node] {
            return value.clone();
        }
        let value = self.find(node);
        self.known[node] = Some(value.clone());
        value
    }

    fn find(&mut self, node: usize) -> Value {
        match self.node(node) {
            Node::Fixed(value) => {
                let set = self.values.get(node).and_then(Option::as_ref);
                set.unwrap_or(value).clone()
            }
            Node::Not(input) => Value::Flag(!self.is(*input)),
            Node::All(inputs) => {
                // All are asked, because springs below them have to move on.
                let met = inputs.iter().filter(|input| self.is(**input)).count();
                Value::Flag(met == inputs.len())
            }
            Node::Any(inputs) => {
                Value::Flag(inputs.iter().filter(|input| self.is(**input)).count() > 0)
            }
            Node::Named {
                input,
                names,
                is_wanted,
            } => {
                let Value::Name(found) = self.value(*input) else {
                    return Value::Flag(false);
                };
                // The game writes some names in capitals, and others not.
                let is_it = |name: &String| name.eq_ignore_ascii_case(&found);
                Value::Flag(names.iter().any(is_it) == *is_wanted)
            }
            Node::Compared { input, than, how } => Value::Flag(how.is(self.number(*input), *than)),
            Node::Over { state, early } => {
                let Memory {
                    clock, has_begun, ..
                } = self.memories[*state];
                let is_over =
                    clock.seconds <= 0.0 || clock.share >= 1.0 - early / clock.seconds - LEAST;
                Value::Flag(has_begun && is_over)
            }
            Node::Timed {
                state,
                than,
                how,
                measure,
            } => {
                let memory = &self.memories[*state];
                let passed = match measure {
                    Measure::Share => memory.clock.share,
                    Measure::Played => memory.clock.share * memory.clock.seconds,
                    Measure::Since => memory.since,
                };
                Value::Flag(memory.has_begun && how.is(passed, *than))
            }
            Node::Happened(events) => {
                Value::Flag(events.iter().any(|event| self.events.contains(&**event)))
            }
            Node::Angle { input, axis } => {
                let Value::Way(way) = self.value(*input) else {
                    return Value::Number(0.0);
                };
                let angle = match axis {
                    Axis::Sideways => way.y.atan2(way.x),
                    Axis::Up => way.z.atan2(Vec2::new(way.x, way.y).length()),
                };
                Value::Number(angle.to_degrees())
            }
            _ => self
                .calculate(node)
                .map_or(Value::Flag(false), Value::Number),
        }
    }

    /// Returns the number that a node works out from others.
    fn calculate(&mut self, node: usize) -> Option<f32> {
        let number = match self.node(node) {
            Node::Spring {
                input,
                hertz,
                damping,
            } => {
                let target = self.number(*input);
                self.spring(node, target, *hertz, *damping)
            }
            Node::Clamped { input, least, most } => self.number(*input).min(*most).max(*least),
            Node::Eased {
                input,
                seconds,
                easing,
            } => {
                let target = self.number(*input);
                self.ease(node, target, *seconds, *easing)
            }
            Node::Picked { options, otherwise } => {
                // All are asked, because springs below them have to move on.
                let met = options.iter().filter(|(condition, _)| self.is(*condition));
                let met: Vec<_> = met.map(|(_, number)| *number).collect();
                met.first().copied().unwrap_or(*otherwise)
            }
            Node::Math {
                kind,
                input,
                other,
                is_absolute,
                is_negated,
            } => {
                let (one, other) = (self.number(*input), self.side(*other));
                let number = match kind {
                    Operation::Add => one + other,
                    Operation::Subtract => one - other,
                    Operation::Multiply => one * other,
                    Operation::Divide if other == 0.0 => 0.0,
                    Operation::Divide => one / other,
                };
                let number = if *is_absolute { number.abs() } else { number };
                if *is_negated { -number } else { number }
            }
            _ => return None,
        };
        Some(number)
    }

    /// Follows a number like a spring, which swings over if its damping is less than 1.
    fn spring(&mut self, node: usize, target: f32, hertz: f32, damping: f32) -> f32 {
        let memory = &mut self.memories[node];
        let place = memory.place.unwrap_or(target);
        let rate = TAU * hertz;
        let away = place - target;
        if damping < 1.0 {
            let swing = rate * (1.0 - damping * damping).sqrt();
            let slowing = damping * rate;
            let pull = (memory.speed + slowing * away) / swing.max(LEAST);
            let (sin, cos) = (swing * self.seconds).sin_cos();
            let left = (-slowing * self.seconds).exp();
            let place = target + left * (away * cos + pull * sin);
            memory.speed = left
                * ((pull * swing - slowing * away) * cos - (away * swing + slowing * pull) * sin);
            memory.place = Some(place);
            return place;
        }
        let pull = memory.speed + rate * away;
        let left = (-rate * self.seconds).exp();
        let place = target + (away + pull * self.seconds) * left;
        memory.speed = (memory.speed - rate * pull * self.seconds) * left;
        memory.place = Some(place);
        place
    }

    /// Moves over to a number, and starts again from where it is whenever that changes.
    fn ease(&mut self, node: usize, target: f32, seconds: f32, easing: Easing) -> f32 {
        let memory = &mut self.memories[node];
        let place = memory.place.unwrap_or(target);
        if (place - target).abs() < NEAR || seconds <= 0.0 {
            memory.way = [target; 2];
            memory.since = 0.0;
            memory.place = Some(target);
            return target;
        }
        if memory.way[1] != target {
            memory.way = [place, target];
            memory.since = 0.0;
        }
        memory.since += self.seconds;
        let [from, to] = memory.way;
        let place = from + (to - from) * easing.at((memory.since / seconds).min(1.0));
        memory.place = Some(place);
        place
    }

    fn side(&mut self, side: Side) -> f32 {
        match side {
            Side::Node(node) => self.number(node),
            Side::Number(number) => number,
        }
    }

    fn is(&mut self, node: usize) -> bool {
        match self.value(node) {
            Value::Flag(is_true) => is_true,
            Value::Number(number) => number != 0.0,
            _ => false,
        }
    }

    fn number(&mut self, node: usize) -> f32 {
        match self.value(node) {
            Value::Number(number) => number,
            Value::Flag(is_true) => f32::from(u8::from(is_true)),
            _ => 0.0,
        }
    }

    fn mask(&mut self, node: usize) -> Option<Mask> {
        if self.masks[node].is_none() {
            self.masks[node] = match self.node(node) {
                Node::Mask(mask) => Some(Arc::clone(mask)),
                Node::Switch {
                    input,
                    on,
                    off,
                    seconds,
                } => {
                    let target = f32::from(u8::from(self.is(*input)));
                    let place = self.memories[node].place.unwrap_or(target);
                    let most = match *seconds > 0.0 {
                        true => self.seconds / seconds,
                        false => 1.0,
                    };
                    let place = place + (target - place).clamp(-most, most);
                    self.memories[node].place = Some(place);
                    let (off, on) = (self.mask(*off), self.mask(*on));
                    between(off.as_ref(), on.as_ref(), place)
                }
                _ => None,
            };
        }
        self.masks[node].clone()
    }

    /// Starts a node over, at a share of its time.
    fn begin(&mut self, node: usize, share: f32) {
        self.memories[node] = Memory {
            clock: Clock {
                share,
                seconds: 0.0,
            },
            has_begun: true,
            ..Memory::default()
        };
        let clock = match self.node(node) {
            Node::Clip { clip, speed, .. } => {
                let seconds = self.animations.clip(*clip).map_or(0.0, |clip| clip.seconds);
                let seconds = match *speed > 0.0 {
                    true => seconds / speed,
                    false => 0.0,
                };
                Clock { share, seconds }
            }
            Node::Row { by, inputs, .. } => {
                if matches!(self.node(*by), Node::Spring { .. } | Node::Eased { .. }) {
                    // A row starts where its number is now, without the way there.
                    self.memories[*by] = Memory::default();
                    self.known[*by] = None;
                }
                inputs.iter().for_each(|input| self.begin(*input, share));
                return;
            }
            Node::Plane { inputs, .. } => {
                inputs.iter().for_each(|input| self.begin(*input, share));
                return;
            }
            Node::Choice(options) => {
                let mut met = options.iter();
                let met = met.find(|(condition, _)| self.is(*condition));
                let (_, chosen) = met.unwrap_or(&options[0]);
                self.memories[node].chosen = *chosen;
                self.begin_below(*chosen, share)
            }
            Node::State(State {
                pose: Some(pose), ..
            })
            | Node::Passed(Some(pose)) => self.begin_below(*pose, share),
            Node::Aim(aim) => self.begin_below(aim.pose, share),
            Node::Machine { states, first } => {
                let is_met = |stay: &Stay| stay.entry.is_some_and(|condition| self.is(condition));
                let chosen = states.iter().position(is_met).unwrap_or(*first);
                self.memories[node].chosen = chosen;
                self.begin_below(states[chosen].state, share)
            }
            Node::Layers { base, layers } => {
                let clock = self.begin_below(*base, share);
                layers.iter().for_each(|layer| self.begin(layer.pose, 0.0));
                clock
            }
            _ => return,
        };
        self.memories[node].clock = Clock { share, ..clock };
    }

    /// Starts the pose of a node, and returns its clock, which is also the one of that node.
    fn begin_below(&mut self, node: usize, share: f32) -> Clock {
        self.begin(node, share);
        self.memories[node].clock
    }

    /// Moves a node on, and returns its pose.
    ///
    /// Poses that are mixed get the share from the one above them, so that their feet stay together.
    fn advance(&mut self, node: usize, share: Option<f32>) -> Shown {
        match self.node(node) {
            Node::Clip {
                clip,
                loops,
                backward,
                ..
            } => {
                let from = self.memories[node].clock.share;
                let share = self.tick(node, *loops, share);
                self.pass_events(*clip, from, share);
                let is_backward = backward.is_some_and(|backward| self.is(backward));
                let share = if is_backward { 1.0 - share } else { share };
                Shown::full(Blended::Clip { clip: *clip, share })
            }
            Node::Still { clip, share } => Shown::full(Blended::Clip {
                clip: *clip,
                share: self.side(*share),
            }),
            Node::Rest(pose) => Shown::full(Blended::Held(Arc::clone(pose))),
            Node::Zero => Shown::full(Blended::Zero),
            Node::Row {
                by,
                spans,
                inputs,
                loops,
            } => {
                let first = spans.first().map_or(0.0, |span| span.from);
                let last = spans.last().map_or(0.0, |span| span.to);
                let at = self.number(*by).min(last).max(first);
                let span = spans.iter().find(|span| at <= span.to);
                let Some(span) = span.or(spans.last()) else {
                    return Shown::NOTHING;
                };
                let length = span.to - span.from;
                let mixed = match length > 0.0 {
                    true => ((at - span.from) / length).clamp(0.0, 1.0),
                    false => 0.0,
                };
                let poses = span.poses.map(|pose| inputs[pose]);
                let parts = [(poses[0], 1.0 - mixed), (poses[1], mixed)];
                self.mix(node, &parts, *loops, share)
            }
            Node::Plane {
                by,
                triangles,
                inputs,
                loops,
            } => {
                let at = Vec2::new(self.number(by[0]), self.number(by[1]));
                let shares = triangles.iter().map(|triangle| {
                    let [x, y] = (triangle.shares * (at - triangle.origin)).to_array();
                    let shares = Vec3::new(1.0 - x - y, x, y);
                    (triangle, shares)
                });
                // The one that has the place in it, or else is the closest.
                let best =
                    shares.max_by(|(_, a), (_, b)| a.min_element().total_cmp(&b.min_element()));
                let Some((triangle, shares)) = best else {
                    return Shown::NOTHING;
                };
                let shares = shares.clamp(Vec3::ZERO, Vec3::ONE);
                let shares = (shares / shares.element_sum()).to_array();
                let parts: Vec<_> = triangle
                    .poses
                    .iter()
                    .map(|pose| inputs[*pose])
                    .zip(shares)
                    .collect();
                self.mix(node, &parts, *loops, share)
            }
            Node::Choice(_) => {
                let chosen = self.memories[node].chosen;
                self.pass(node, chosen, share)
            }
            Node::State(state) => self.state(node, state, share),
            Node::Machine { states, .. } => self.machine(node, states, share),
            Node::Layers { base, layers } => {
                let mut shown = self.pass(node, *base, share);
                for layer in layers {
                    self.layer(&mut shown, layer);
                }
                Shown {
                    weight: 1.0,
                    mask: None,
                    ..shown
                }
            }
            Node::Aim(aim) => self.aim(node, aim, share),
            Node::Passed(Some(pose)) => self.pass(node, *pose, share),
            _ => Shown::NOTHING,
        }
    }

    fn aim(&mut self, node: usize, aim: &Aim, share: Option<f32>) -> Shown {
        let mut shown = self.pass(node, aim.pose, share);
        let weight = self.number(aim.weight).min(1.0);
        let [pitch, yaw] = [aim.pitch, aim.yaw].map(|angle| self.number(angle));
        if weight > 0.0 {
            shown.pose = shown.pose.map(|below| Blended::Aimed {
                below: Box::new(below),
                node,
                pitch,
                yaw,
                weight,
            });
        }
        shown
    }

    /// Moves the pose below a node on, whose clock is also the one of the node.
    fn pass(&mut self, node: usize, below: usize, share: Option<f32>) -> Shown {
        let shown = self.advance(below, share);
        self.memories[node].clock = self.memories[below].clock;
        shown
    }

    /// Notes what happens in an animation between two shares of its time.
    fn pass_events(&mut self, clip: usize, from: f32, to: f32) {
        let clip = self.animations.clip(clip);
        for event in clip.into_iter().flat_map(|clip| clip.events(from, to)) {
            // Slow and fast steps are mixed, but every foot only comes down once.
            if !self.passed.contains(event) {
                self.passed.push(event.clone());
            }
        }
    }

    /// Moves the clock of something that plays, and returns its share.
    fn tick(&mut self, node: usize, loops: bool, share: Option<f32>) -> f32 {
        let clock = &mut self.memories[node].clock;
        clock.share = match share {
            Some(share) => share,
            None if clock.seconds <= 0.0 => 1.0,
            None if loops => (clock.share + self.seconds / clock.seconds).fract(),
            None => (clock.share + self.seconds / clock.seconds).min(1.0),
        };
        clock.share
    }

    /// Mixes poses that all are at the same share of their time.
    fn mix(
        &mut self,
        node: usize,
        parts: &[(usize, f32)],
        loops: bool,
        share: Option<f32>,
    ) -> Shown {
        let seconds = parts
            .iter()
            .map(|(pose, weight)| self.memories[*pose].clock.seconds * weight);
        self.memories[node].clock.seconds = seconds.sum();
        let share = self.tick(node, loops, share);
        let mut mixed: Option<Blended> = None;
        let mut total = 0.0;
        for (pose, weight) in parts {
            let before = self.passed.len();
            let next = self.advance(*pose, Some(share)).pose;
            if *weight <= LEAST {
                self.passed.truncate(before);
            }
            let Some(next) = next.filter(|_| *weight > LEAST) else {
                continue;
            };
            total += weight;
            mixed = Some(match mixed {
                Some(mixed) => mixed.under(next, weight / total, None, false),
                None => next,
            });
        }
        Shown {
            pose: mixed,
            ..Shown::NOTHING
        }
    }

    fn state(&mut self, node: usize, state: &'a State, share: Option<f32>) -> Shown {
        self.memories[node].since += self.seconds;
        let shown = match state.pose {
            Some(pose) => self.pass(node, pose, share),
            None => Shown::NOTHING,
        };
        let clock = self.memories[node].clock;
        let left = (1.0 - clock.share) * clock.seconds;
        let due = state.near_end.iter();
        let due = due.filter(|(_, seconds)| left <= seconds + LEAST);
        self.events.extend(due.map(|(event, _)| event.as_str()));
        self.events
            .extend(state.meanwhile.iter().map(String::as_str));
        let weight = match (state.is_off, state.weight) {
            (true, _) => 0.0,
            (_, Some(weight)) => shown.weight * self.number(weight),
            _ => shown.weight,
        };
        let mask = state.mask.and_then(|mask| self.mask(mask));
        Shown {
            pose: shown.pose,
            weight,
            mask: both(shown.mask, mask),
        }
    }

    fn machine(&mut self, node: usize, states: &'a [Stay], share: Option<f32>) -> Shown {
        let mut fading = self.memories[node].fading.take();
        fading = fading.filter(|fading| fading.share < 1.0);
        let chosen = self.memories[node].chosen;
        let shown = match &mut fading {
            Some(fading) => self.fade(states, fading, share),
            None => self.advance(states[chosen].state, share),
        };
        // At most one exit is taken in each step, and only after everything moved on.
        for exit in &states[chosen].exits {
            let is_seen = fading.as_ref().is_some_and(|fading| fading.has(exit.to));
            if (is_seen && !exit.is_forced) || !self.is(exit.condition) {
                continue;
            }
            let from = match fading.take() {
                _ if is_seen || exit.to == chosen => Source::Held(self.held(&shown)),
                Some(fading) => Source::Fading(fading),
                None => Source::State(chosen),
            };
            fading = Some(self.leave(states, chosen, exit, from));
            self.memories[node].chosen = exit.to;
            break;
        }
        let chosen = self.memories[node].chosen;
        self.memories[node].clock = self.memories[states[chosen].state].clock;
        self.memories[node].fading = fading;
        shown
    }

    /// Begins the state to which an exit leads.
    fn leave(&mut self, states: &'a [Stay], left: usize, exit: &Exit, from: Source) -> Box<Fading> {
        let (old, new) = (states[left].state, states[exit.to].state);
        if let Node::State(state) = self.node(old) {
            self.events.extend(state.at_end.iter().map(String::as_str));
        }
        if let Node::State(state) = self.node(new) {
            self.events
                .extend(state.at_start.iter().map(String::as_str));
        }
        self.begin(new, 0.0);
        let seconds = self.memories[new].clock.seconds;
        if exit.fade.skipped > 0.0 && seconds > 0.0 {
            self.begin(new, (exit.fade.skipped / seconds).min(1.0));
        }
        Box::new(Fading {
            from,
            to: exit.to,
            fade: exit.fade,
            share: match exit.fade.seconds > 0.0 {
                true => 0.0,
                false => 1.0,
            },
        })
    }

    /// Moves both sides of a fade on, and mixes them.
    fn fade(&mut self, states: &'a [Stay], fading: &mut Fading, share: Option<f32>) -> Shown {
        fading.share = match fading.fade.seconds > 0.0 {
            true => (fading.share + self.seconds / fading.fade.seconds).min(1.0),
            false => 1.0,
        };
        if let Source::Fading(from) = &fading.from
            && from.share >= 1.0
        {
            fading.from = Source::State(from.to);
        }
        let old = match &mut fading.from {
            Source::State(state) => self.advance(states[*state].state, share),
            Source::Fading(from) => self.fade(states, from, share),
            Source::Held(shown) => shown.clone(),
        };
        let new = self.advance(states[fading.to].state, share);
        let seen = fading.seen();
        // A side that changes nothing has no say in which bones follow.
        let mask = match (
            old.weight == 0.0 && old.mask.is_none(),
            new.weight == 0.0 && new.mask.is_none(),
        ) {
            (_, true) => old.mask,
            (true, _) => new.mask,
            _ => between(old.mask.as_ref(), new.mask.as_ref(), seen),
        };
        Shown {
            pose: match (old.pose, new.pose) {
                (Some(old), Some(new)) => Some(old.under(new, seen, None, false)),
                (old, new) => old.or(new),
            },
            weight: old.weight * (1.0 - seen) + new.weight * seen,
            mask,
        }
    }

    /// Returns a pose that no longer depends on what else happens.
    fn held(&self, shown: &Shown) -> Shown {
        let pose = shown.pose.as_ref();
        let pose = pose.map(|pose| Blended::Held(pose.pose(self.animations).into()));
        Shown {
            pose,
            ..shown.clone()
        }
    }

    /// Puts a layer on top of a pose, and moves it on even while it can't be seen.
    fn layer(&mut self, below: &mut Shown, layer: &Layer) {
        let before = self.passed.len();
        let shown = self.advance(layer.pose, None);
        let weight = layer.weight.map_or(1.0, |weight| self.number(weight)) * shown.weight;
        let mask = layer.mask.and_then(|mask| self.mask(mask));
        let mask = both(shown.mask, mask);
        if weight <= 0.0 {
            self.passed.truncate(before);
        } else if let Some(above) = shown.pose {
            let pose = below.pose.take().unwrap_or_default();
            below.pose = Some(pose.under(above, weight, mask, layer.adds));
        }
    }
}

impl Comparison {
    fn is(self, number: f32, than: f32) -> bool {
        match self {
            Comparison::Least => number >= than,
            Comparison::Most => number <= than,
            Comparison::More => number > than,
            Comparison::Less => number < than,
            Comparison::Near(slack) => (number - than).abs() <= slack,
        }
    }
}

/// Returns a mask that lets through what both of these do.
fn both(one: Option<Mask>, other: Option<Mask>) -> Option<Mask> {
    match (one, other) {
        (Some(one), Some(other)) => Some(one.iter().zip(&*other).map(|(a, b)| a * b).collect()),
        (one, other) => one.or(other),
    }
}

/// Returns a mask on the way from one to another, where none lets everything through.
fn between(from: Option<&Mask>, to: Option<&Mask>, share: f32) -> Option<Mask> {
    let count = from.or(to)?.len();
    let part = |mask: Option<&Mask>, bone: usize| mask.map_or(1.0, |mask| mask[bone]);
    let shares = (0..count).map(|bone| part(from, bone) * (1.0 - share) + part(to, bone) * share);
    Some(shares.collect())
}

#[cfg(test)]
mod tests {
    use glam::Quat;
    use serde_json::{Value as Json, json};

    use super::super::clip::tests::rising;
    use super::super::graph::tests::read;
    use super::*;
    use crate::Wardrobe;

    /// Creates animations whose graph has a flag for each name first, and then these nodes.
    fn animations(flags: &[&str], nodes: &[Json], clips: Vec<Clip>) -> Animations {
        let flag = json!({ "_class": "CControlParameterBoolNode", "m_defaultValue": false });
        let nodes = [vec![flag; flags.len()], nodes.to_vec()].concat();
        let mut problems = Vec::new();
        let graph = read(flags, &nodes, &mut problems).unwrap();
        assert!(problems.is_empty(), "{problems:?}");
        Animations {
            graph,
            clips: clips.into_iter().map(Some).collect(),
        }
    }

    fn clip(clip: usize, loops: bool) -> Json {
        json!({
            "_class": "CClipNode", "m_dataSlotIdx": clip,
            "m_allowLooping": loops, "m_speedMultiplier": 1.0,
        })
    }

    fn state(pose: i32) -> Json {
        json!({ "_class": "CStateNode", "m_childNodeIdx": pose })
    }

    fn fade(seconds: f32) -> Json {
        json!({ "_class": "CTransitionNode", "m_duration": seconds, "m_blendWeightEasingOp": 0 })
    }

    /// Is a machine with the node, and the exits of each state with where they lead and when.
    fn machine(fade: usize, states: &[(usize, &[(usize, usize)])]) -> Json {
        let states = states.iter().map(|(state, exits)| {
            let exits = exits.iter().map(|(to, condition)| {
                json!({
                    "m_targetStateIdx": to, "m_conditionNodeIdx": condition,
                    "m_transitionNodeIdx": fade,
                })
            });
            json!({ "m_stateNodeIdx": state, "m_transitionDefinition": exits.collect::<Vec<_>>() })
        });
        json!({
            "_class": "CStateMachineNode", "m_defaultStateIndex": 0,
            "m_stateDefinition": states.collect::<Vec<_>>(),
        })
    }

    fn height(actor: &Actor, animations: &Animations) -> f32 {
        actor.pose(animations).bones[1].place.z
    }

    #[track_caller]
    fn assert_near(found: f32, expected: f32) {
        assert!((found - expected).abs() < 1e-3, "{found} is not {expected}");
    }

    #[test]
    fn animations_loop_or_stay_at_their_end() {
        for (loops, expected) in [(true, 1.0), (false, 4.0)] {
            let animations = animations(&[], &[clip(0, loops)], vec![rising(2.0, [0.0, 4.0])]);
            let mut actor = Actor::new(&animations);
            actor.step(&animations, 1.5);
            assert_near(height(&actor, &animations), 3.0);
            actor.step(&animations, 1.0);
            assert_near(height(&actor, &animations), expected);
        }
    }

    /// Creates three states of the heights 0, 8 and 20, which the flags `up` and `far` lead through.
    fn three() -> Animations {
        let mut nodes = vec![clip(0, false), clip(1, false), clip(2, false)];
        nodes.extend([state(2), state(3), state(4), fade(1.0)]);
        nodes.push(machine(
            8,
            &[(5, &[(1, 0)]), (6, &[(2, 1), (0, 1)]), (7, &[])],
        ));
        let clips = [0.0, 8.0, 20.0].map(|height| rising(9.0, [height; 2]));
        animations(&["up", "far"], &nodes, clips.into())
    }

    #[test]
    fn a_signal_only_counts_for_one_step() {
        let animations = three();
        let mut actor = Actor::new(&animations);
        actor.step(&animations, 0.5);
        actor.signal(&animations, "far", Value::Flag(true));
        actor.step(&animations, 0.5);
        // The first state does not listen to it, so nothing happens later either.
        actor.set(&animations, "up", Value::Flag(true));
        for expected in [0.0, 4.0, 8.0, 8.0] {
            actor.step(&animations, 0.5);
            assert_near(height(&actor, &animations), expected);
        }
    }

    #[test]
    fn a_state_can_be_left_while_it_fades_in() {
        let animations = three();
        let mut actor = Actor::new(&animations);
        for flag in ["up", "far"] {
            actor.set(&animations, flag, Value::Flag(true));
        }
        // Only one exit is taken in each step.
        for expected in [0.0, 2.0, 0.75 * 4.0 + 0.25 * 20.0] {
            actor.step(&animations, 0.25);
            assert_near(height(&actor, &animations), expected);
        }
        actor.step(&animations, 1.0);
        assert_near(height(&actor, &animations), 20.0);
    }

    #[test]
    fn a_state_that_fades_out_is_only_entered_again_when_forced() {
        for is_forced in [false, true] {
            let mut back = machine(6, &[(4, &[(1, 0)]), (5, &[(0, 1)])]);
            back["m_stateDefinition"][1]["m_transitionDefinition"][0]["m_canBeForced"] =
                json!(is_forced);
            let nodes = [
                clip(0, false),
                clip(1, false),
                state(2),
                state(3),
                fade(1.0),
                back,
            ];
            let clips = vec![rising(9.0, [0.0; 2]), rising(9.0, [8.0; 2])];
            let animations = animations(&["up", "down"], &nodes, clips);
            let mut actor = Actor::new(&animations);
            actor.set(&animations, "up", Value::Flag(true));
            actor.step(&animations, 0.5);
            actor.set(&animations, "up", Value::Flag(false));
            actor.set(&animations, "down", Value::Flag(true));
            actor.step(&animations, 0.5);
            assert_near(height(&actor, &animations), 4.0);
            actor.step(&animations, 0.25);
            let expected = if is_forced { 3.0 } else { 6.0 };
            assert_near(height(&actor, &animations), expected);
        }
    }

    #[test]
    fn a_state_that_is_over_leads_on_by_itself() {
        let over = json!({
            "_class": "CStateCompletedConditionNode", "m_sourceStateNodeIdx": 2,
            "m_transitionDuration": 0.5,
        });
        let mut nodes = vec![clip(0, false), clip(1, false), state(0), state(1)];
        nodes.extend([over, fade(0.0), machine(5, &[(2, &[(1, 4)]), (3, &[])])]);
        let clips = vec![rising(2.0, [0.0; 2]), rising(2.0, [8.0; 2])];
        let animations = animations(&[], &nodes, clips);
        let mut actor = Actor::new(&animations);
        for expected in [0.0, 0.0, 8.0] {
            actor.step(&animations, 0.75);
            assert_near(height(&actor, &animations), expected);
        }
    }

    #[test]
    fn a_layer_is_added_to_what_is_below() {
        let layers = json!({
            "_class": "CLayerBlendNode", "m_baseNodeIdx": 1,
            "m_layerDefinitions": [{ "m_inputNodeIdx": 7, "m_blendMode": 1 }],
        });
        let mut off = state(-1);
        off["m_isOffState"] = json!(true);
        let mut nodes = vec![clip(0, false), clip(1, false), off, state(2), fade(1.0)];
        // The first flag has the number 0, so the machine gets its nodes one later.
        nodes.extend([json!({ "_class": "CNotNode", "m_inputValueNodeIdx": 0 })]);
        nodes.extend([machine(5, &[(3, &[(1, 0)]), (4, &[(0, 6)])]), layers]);
        let clips = vec![rising(9.0, [5.0; 2]), rising(9.0, [2.0; 2])];
        let animations = animations(&["wave"], &nodes, clips);
        let mut actor = Actor::new(&animations);
        actor.set(&animations, "wave", Value::Flag(true));
        for expected in [5.0, 6.0, 7.0] {
            actor.step(&animations, 0.5);
            assert_near(height(&actor, &animations), expected);
        }
        actor.set(&animations, "wave", Value::Flag(false));
        for expected in [7.0, 6.0, 5.0] {
            actor.step(&animations, 0.5);
            assert_near(height(&actor, &animations), expected);
        }
    }

    #[test]
    fn mixed_animations_keep_the_same_pace() {
        let row = json!({
            "_class": "CBlend1DNode", "m_sourceNodeIndices": [0, 1], "m_allowLooping": true,
            "m_parameterValueNodeIdx": 2, "m_blendRanges": [
                { "m_inputIdx0": 0, "m_inputIdx1": 1, "m_paramRangeStart": 0.0, "m_paramRangeEnd": 4.0 },
            ],
        });
        let nodes = [
            clip(0, true),
            clip(1, true),
            json!({ "_class": "CConstFloatNode", "m_value": 1.0 }),
            row,
        ];
        let clips = vec![rising(1.0, [0.0, 1.0]), rising(3.0, [0.0, 1.0])];
        let animations = animations(&[], &nodes, clips);
        let mut actor = Actor::new(&animations);
        // A quarter of the way to the longer one, both take one and a half seconds.
        actor.step(&animations, 0.75);
        assert_near(height(&actor, &animations), 0.5);
    }

    /// Returns the heights of a pose that gets higher with a number, which the flag `up` sets to 1, after some steps.
    fn heights(mut number: Json, seconds: f32, steps: usize) -> Vec<f32> {
        number["m_inputValueNodeIdx"] = json!(0);
        let still = json!({
            "_class": "CAnimationPoseNode", "m_dataSlotIdx": 0, "m_poseTimeValueNodeIdx": 2,
            "m_inputTimeRemapRange": { "m_begin": 0.0, "m_end": 1.0 },
        });
        // A pose can't be higher than the end of its animation, so there is room above 1.
        let half = json!({
            "_class": "CFloatMathNode", "m_operator": 2, "m_inputValueNodeIdxA": 1, "m_valueB": 0.5,
        });
        let animations = animations(
            &["up"],
            &[number, half, still],
            vec![rising(1.0, [0.0, 2.0])],
        );
        let mut actor = Actor::new(&animations);
        actor.step(&animations, seconds);
        actor.set(&animations, "up", Value::Flag(true));
        let steps = (0..steps).map(|_| {
            actor.step(&animations, seconds);
            height(&actor, &animations)
        });
        steps.collect()
    }

    #[test]
    fn an_ease_takes_its_time_in_each_way() {
        let ease =
            |easing| json!({ "_class": "CFloatEaseNode", "m_easeTime": 1.0, "m_easingOp": easing });
        for (easing, expected) in [
            (0, [0.25, 0.5, 0.75, 1.0]),
            (1, [0.0625, 0.25, 0.5625, 1.0]),
            (2, [0.4375, 0.75, 0.9375, 1.0]),
            (3, [0.125, 0.5, 0.875, 1.0]),
        ] {
            let heights = heights(ease(easing), 0.25, 5);
            for (found, expected) in heights.iter().zip(expected.into_iter().chain([1.0])) {
                assert_near(*found, expected);
            }
        }
    }

    #[test]
    fn a_loose_spring_swings_over() {
        let spring = |damping| json!({ "_class": "CFloatSpringNode", "m_hertz": 1.0, "m_dampingRatio": damping });
        let highest = |damping| {
            let heights = heights(spring(damping), 0.01, 300);
            assert_near(heights[299], 1.0);
            heights.into_iter().fold(0.0, f32::max)
        };
        assert_near(highest(1.0), 1.0);
        // This is by how much such a spring swings over.
        assert_near(
            highest(0.7),
            1.0 + (-TAU / 2.0 * 0.7 / 0.51_f32.sqrt()).exp(),
        );
        // The size of the steps does not matter.
        let [fine, coarse] = [(0.01, 20), (0.1, 2)].map(|(seconds, steps)| {
            let heights = heights(spring(0.7), seconds, steps);
            heights[steps - 1]
        });
        assert_near(fine, coarse);
    }

    #[test]
    fn a_clip_can_play_backward() {
        let mut clip = clip(0, false);
        clip["m_playInReverseValueNodeIdx"] = json!(0);
        let animations = animations(&["back"], &[clip], vec![rising(1.0, [0.0, 4.0])]);
        let mut actor = Actor::new(&animations);
        actor.step(&animations, 0.25);
        assert_near(height(&actor, &animations), 1.0);
        actor.set(&animations, "back", Value::Flag(true));
        actor.step(&animations, 0.25);
        assert_near(height(&actor, &animations), 2.0);
        actor.step(&animations, 0.25);
        assert_near(height(&actor, &animations), 1.0);
    }

    #[test]
    fn numbers_are_picked_clamped_and_calculated() {
        let constant = |value: f32| json!({ "_class": "CConstFloatNode", "m_value": value });
        let math = |kind, one, other| {
            json!({
                "_class": "CFloatMathNode", "m_operator": kind,
                "m_inputValueNodeIdxA": one, "m_inputValueNodeIdxB": other,
            })
        };
        let mut less = math(1, 2, 3);
        less["m_returnNegatedResult"] = json!(true);
        let nodes = [
            json!({
                "_class": "CFloatSelectorNode", "m_conditionNodeIndices": [0], "m_values": [0.25],
                "m_defaultValue": 7.0, "m_easingOp": 22,
            }),
            json!({
                "_class": "CFloatClampNode", "m_inputValueNodeIdx": 1,
                "m_clampMin": 0.0, "m_clampMax": 1.0,
            }),
            constant(1.5),
            less,
            json!({
                "_class": "CAnimationPoseNode", "m_dataSlotIdx": 0, "m_poseTimeValueNodeIdx": 4,
                "m_inputTimeRemapRange": { "m_begin": 0.0, "m_end": 1.0 },
            }),
        ];
        let animations = animations(&["low"], &nodes, vec![rising(1.0, [0.0, 2.0])]);
        let mut actor = Actor::new(&animations);
        actor.step(&animations, 0.1);
        assert_near(height(&actor, &animations), 1.0);
        actor.set(&animations, "low", Value::Flag(true));
        actor.step(&animations, 0.1);
        assert_near(height(&actor, &animations), 2.0);
    }

    /// Is a body in the pose of the game that someone has after some steps of 0.05 seconds.
    struct Played {
        actor: Actor,
        animations: Animations,
        names: Vec<String>,
    }

    impl Played {
        fn new() -> Self {
            let wardrobe = Wardrobe::open("puddle_pond", 1024).unwrap().unwrap();
            let animations = wardrobe.animations.unwrap();
            let bones = wardrobe.pieces[0].bones.iter();
            let mut played = Played {
                actor: Actor::new(&animations),
                animations,
                names: bones.map(|bone| bone.name.clone()).collect(),
            };
            played.set("on_ground", Value::Flag(true));
            played.go(2.0);
            played
        }

        fn set(&mut self, name: &str, value: Value) {
            assert!(self.animations.parameter(name).is_some(), "{name} is gone");
            self.actor.set(&self.animations, name, value);
        }

        fn act(&mut self, action: &str) {
            let action = Value::Name(action.into());
            self.actor.signal(&self.animations, "action", action);
        }

        fn go(&mut self, seconds: f32) {
            for _ in 0..(seconds / 0.05).round() as usize {
                self.actor.step(&self.animations, 0.05);
            }
        }

        /// Returns by how many degrees a bone is turned otherwise than in another one.
        fn differs(&self, other: &Self, bone: &str) -> f32 {
            let bone = self.names.iter().position(|name| name == bone).unwrap();
            let turns = [self, other].map(|one| one.actor.pose(&one.animations).bones[bone].turn);
            let turn: Quat = turns[0].inverse() * turns[1];
            turn.angle_between(Quat::IDENTITY).to_degrees()
        }
    }

    #[test]
    #[ignore = "needs the files of the game"]
    fn emotes_of_the_game_are_combined_like_there() {
        // Someone who walks and claps moves the legs like someone who only walks.
        let (mut walks, mut claps) = (Played::new(), Played::new());
        for one in [&mut walks, &mut claps] {
            one.set("move_speed", Value::Number(150.0));
        }
        claps.set("action_loop", Value::Flag(true));
        claps.act("CLAP");
        walks.go(1.0);
        claps.go(1.0);
        assert!(claps.differs(&walks, "upper_arm_R") > 10.0);
        assert!(claps.differs(&walks, "thigh_R") < 5.0);

        // Another small emote is ignored until the first one is over.
        let (mut waves, mut nods) = (Played::new(), Played::new());
        waves.act("WAVE");
        nods.act("WAVE");
        waves.go(0.5);
        nods.go(0.5);
        nods.act("NOD_NO");
        waves.go(0.5);
        nods.go(0.5);
        assert!(waves.differs(&nods, "head") < 1e-3);

        // Someone who sits also fishes with the legs of someone who sits.
        let (mut sits, mut fishes, mut stands) = (Played::new(), Played::new(), Played::new());
        for one in [&mut sits, &mut fishes] {
            one.set("sitting", Value::Flag(true));
            one.set("action_loop_idle", Value::Flag(true));
        }
        for one in [&mut fishes, &mut stands] {
            one.set("fishing", Value::Flag(true));
            one.set("item_held", Value::Flag(true));
        }
        for one in [&mut sits, &mut fishes, &mut stands] {
            one.go(4.0);
        }
        let legs = [&stands, &sits].map(|one| fishes.differs(one, "thigh_R"));
        assert!(legs[0] > 3.0 * legs[1], "{legs:?}");
        assert!(fishes.differs(&sits, "upper_arm_R") > 10.0);
    }
}
