//! Lists small effects around characters, such as sparkles.

use std::time::Duration;

use bevy::math::Affine3A;
use bevy::prelude::*;

/// Are all small effects that can be seen at the shown moment.
#[derive(Clone, Debug, Default, PartialEq, Resource)]
pub struct Effects {
    /// Are the effects, which may have begun earlier.
    pub all: Vec<Effect>,
    /// Is the shown moment as the time since 1970, and 0 without effects, so that nothing changes meanwhile.
    pub now: Duration,
}

/// Is something small that shows for a while.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Effect {
    /// Says what it is.
    pub kind: EffectKind,
    /// Is where it is on the map, in inches with z up.
    pub place: Affine3A,
    /// Is the time since 1970 at which it began.
    pub begin: Duration,
    /// Is another number for each, so that they don't all look the same.
    pub seed: u32,
}

/// Says what an effect is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EffectKind {
    /// Lets something sparkle that is this large.
    Sparkles {
        /// Is the size in the space of [`Effect::place`].
        size: Vec3,
    },
    /// Is a splash with bubbles, where someone fell into the water this fast.
    Dive {
        /// Is in inches per second.
        velocity: Vec3,
    },
    /// Is the splash of a duck that gets into the water, and goes on this fast.
    DuckSplash {
        /// Is in inches per second.
        velocity: Vec3,
    },
    /// Is a small splash, such as for a step in shallow water.
    Splash,
    /// Is a ring around a leg in deeper water.
    Ripple,
    /// Is a ball of dust that flies up behind someone who slides.
    Dust {
        /// Is the direction in which they look.
        ahead: Vec3,
    },
    /// Is what a foot leaves on the ground, which has no particles but changes the ground itself.
    Print {
        /// Is the direction in which they looked.
        ahead: Vec3,
        /// Points away from the ground.
        normal: Vec3,
        /// Says whether it is one of a shoe.
        has_shoes: bool,
    },
    /// Are drops that fly away from someone who shakes them off.
    Shake,
    /// Are the drops of dew that burst.
    Burst,
    /// Are rings around a bobber, for as long as it waits.
    Waiting,
    /// Are rings and splashes around a bobber while a fish bites.
    Biting,
    /// Is the fluff that a dandelion loses in the wind, for as long as it stands.
    Shedding,
    /// Is a piece of the dandelion with which someone flies.
    Fluff,
    /// Is a line that flies along with whoever flies away from here.
    Line {
        /// Is how fast they fly, in inches per second.
        velocity: Vec3,
    },
    /// Are the sparks that fly off a launcher in a part of its time, seen from the launcher.
    Sparks {
        /// Is how far the launcher moves meanwhile, in inches.
        way: Vec3,
    },
    /// Is the light at a launcher when its rocket starts, seen from the launcher.
    Launch,
    /// Is what a rocket leaves behind in a part of its time.
    Trail {
        /// Says what flies there.
        rocket: Rocket,
        /// Is how far it flies meanwhile, in inches.
        way: Vec3,
        /// Is how far it came before, in inches.
        far: f32,
        /// Is for how many seconds it has flown already.
        since: f32,
    },
    /// Is a rocket that bursts.
    Explosion {
        /// Says what bursts there.
        rocket: Rocket,
    },
    /// Is the splash of a fish that leaves the water.
    Leap {
        /// Says whether it is a large one.
        is_large: bool,
    },
}

/// Says for what a rocket is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Rocket {
    /// Comes from the launcher of a player.
    Player {
        /// Is its color, which is far brighter than white.
        color: Vec3,
    },
    /// Celebrates a raid that was won.
    Raid,
    /// Celebrates somebody with a new rank.
    Rank,
}

impl EffectKind {
    /// Is how many seconds of sparks or of a trail belong to one effect.
    pub const PART: f32 = 0.05;

    /// Returns after how many seconds nothing is left of it, unless it goes on until something ends it.
    #[must_use]
    pub fn lasts(self) -> f32 {
        match self {
            EffectKind::Print { .. } => 12.0,
            EffectKind::Fluff => 3.0,
            EffectKind::Line { .. } => 0.4,
            EffectKind::Sparks { .. } => EffectKind::PART + 0.8,
            EffectKind::Launch => 0.25,
            EffectKind::Trail { .. } => EffectKind::PART + 2.0,
            EffectKind::Explosion { .. } => 2.0,
            _ => 2.5,
        }
    }
}
