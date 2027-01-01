//! Plays the animations of shopkeepers and animals up to the shown moment.

use std::time::Duration;

use bevy::mesh::morph::MorphWeights;
use bevy::prelude::*;
use lycan_map::{Actor, Animations, Pose};
use lycan_render::Rig;

use super::act::{BEFORE, STEP, put, swung};

/// Is what the character of somebody does who is no player.
#[derive(Component, Debug, Default)]
pub(crate) struct Reel {
    actor: Actor,
    /// Is the time since 1970 up to which it was played, unless it has to start over.
    at: Option<Duration>,
    /// Is how they look at that time, which others may change before it is shown.
    pub(super) pose: Pose,
    /// Says whether the pose is another one than in the last frame.
    pub(super) is_new: bool,
    /// Is how many steps swinging bones have to go on in this frame, unless they start over.
    pub(super) swings: Option<u32>,
}

/// Is how far from the camera somebody stops to move, in meters, because nobody sees it from there.
const AFAR: f32 = 100.0;

/// Is a step of an animation, as times since 1970.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Span {
    pub(super) from: Duration,
    pub(super) to: Duration,
    /// Says whether nothing that came before counts.
    pub(super) is_first: bool,
}

impl Reel {
    /// Keeps the pose while somebody is too far from the camera, and returns whether that is so.
    pub(super) fn rests(&mut self, place: Vec3, camera: Vec3) -> bool {
        let is_far = place.distance_squared(camera) > AFAR * AFAR;
        // Somebody who was never shown needs a pose first.
        let rests = is_far && self.at.is_some();
        self.is_new &= !rests;
        rests
    }

    /// Plays everything up to a time since 1970, for which `steer` sets the values before each step.
    pub(super) fn go_to(
        &mut self,
        now: Duration,
        animations: &Animations,
        mut steer: impl FnMut(&mut Actor, Span),
    ) {
        let start = now.saturating_sub(BEFORE);
        let last = self.at.filter(|at| (start..=now).contains(at));
        self.swings = swung(last, now);
        self.is_new = last != Some(now);
        if !self.is_new {
            return;
        }
        let mut is_first = last.is_none();
        let mut at = last.unwrap_or_else(|| {
            self.actor = Actor::new(animations);
            start
        });
        while at < now {
            let span = Span {
                from: at,
                to: now.min(at + STEP),
                is_first: std::mem::take(&mut is_first),
            };
            steer(&mut self.actor, span);
            let seconds = (span.to - span.from).as_secs_f32();
            self.actor.step(animations, seconds);
            at = span.to;
        }
        self.at = Some(now);
        self.pose = self.actor.pose(animations);
    }
}

/// Puts the bones and morphs of all who are no players where they are at the shown moment.
pub(crate) fn play(
    mut reels: Query<(&Rig, &Reel, Option<&mut MorphWeights>)>,
    mut bones: Query<&mut Transform>,
) {
    for (rig, reel, weights) in &mut reels {
        if !reel.is_new {
            continue;
        }
        put(&reel.pose, rig, &mut bones);
        if let Some(mut weights) = weights {
            let weights = weights.weights_mut().iter_mut();
            for (weight, shown) in weights.zip(&reel.pose.morphs) {
                *weight = *shown;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whoever_is_far_away_keeps_their_pose() {
        let animations = Animations::sample(&[]);
        let mut reel = Reel::default();
        let camera = Vec3::X * 101.0;
        assert!(!reel.rests(Vec3::ZERO, camera), "it has no pose yet");
        reel.go_to(Duration::from_secs(20), &animations, |_, _| ());
        assert!(!reel.rests(Vec3::X * 2.0, camera) && reel.is_new);
        assert!(reel.rests(Vec3::ZERO, camera) && !reel.is_new);
    }

    #[test]
    fn a_reel_goes_on_until_the_time_goes_back() {
        let animations = Animations::sample(&[]);
        let mut reel = Reel::default();
        let mut go = |seconds| {
            let mut spans = Vec::new();
            let now = Duration::from_secs_f32(seconds);
            reel.go_to(now, &animations, |_, span| spans.push(span));
            (spans, reel.is_new, reel.swings.is_some())
        };
        let (spans, is_new, goes_on) = go(20.0);
        assert_eq!(spans[0].from, Duration::from_secs(12));
        assert_eq!(spans.len() as u128, BEFORE.as_millis() / STEP.as_millis());
        assert!(is_new && !goes_on);
        assert!(spans[0].is_first && !spans[1].is_first);
        assert_eq!(go(20.0), (Vec::new(), false, true));
        let (spans, is_new, goes_on) = go(20.15);
        assert_eq!(spans.len(), 2);
        assert!(is_new && goes_on && !spans[0].is_first);
        assert!(go(20.0).0[0].is_first);
    }
}
