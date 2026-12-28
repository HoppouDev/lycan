//! Tells what everyone does at the shown moment, for all parts of the interface.

use std::time::Duration;

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use lycan_recording::{Moment, PlayerId};

use super::crowd::Crowd;
use crate::playback::{Playback, Someone, everyone};
use crate::recording::{Behavior, Opened};
use crate::view::View;

/// Is the time between two looks while playing.
///
/// Numbers that change more often are hard to read.
const REFRESH: Duration = Duration::from_millis(500);
/// Is over how long a speed is measured.
const STEP: Duration = Duration::from_millis(500);
/// Is how far the camera turns before arrows are updated, in degrees.
const TURN: f32 = 5.0;
/// Is how far down a direction points that has no use on the map.
const STRAIGHT_DOWN: f32 = -0.99;

/// Holds where someone is as seen from the local player.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Away {
    /// Is how far away they are.
    pub(crate) meters: f32,
    /// Is an angle in degrees, with 0 to the right and 90 up.
    pub(crate) direction: f32,
}

/// Tells whether someone moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Activity {
    /// Is in meters per second.
    Moving(f32),
    /// Is for someone who stands or sits.
    Still {
        /// Is how long they have been there.
        time: Duration,
        /// Is set when they already stood there when they were first seen.
        at_least: bool,
    },
}

/// Is what someone who is there does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Person {
    pub(crate) activity: Activity,
    /// Is missing for the player who recorded, and while they are not there.
    pub(crate) away: Option<Away>,
    /// Is at their feet in meters, with y up.
    pub(crate) place: Vec3,
    /// Is where they face on the screen, in degrees with 90 up.
    pub(crate) facing: f32,
}

/// Has everyone who is there.
#[derive(Debug, Default, Resource)]
pub(crate) struct Now {
    pub(crate) people: HashMap<PlayerId, Person>,
    /// Is the moment that this is about.
    pub(crate) moment: Moment,
    /// Is where the camera looks in degrees, on the map from above.
    north: f32,
    /// Is when this was last updated.
    updated: Duration,
}

/// Returns the direction of a vector on the map in degrees, turning left from +x.
fn angle(way: Vec3) -> f32 {
    (-way.z).atan2(way.x).to_degrees()
}

/// Returns where the camera looks on the map, in degrees.
fn ahead(camera: &Transform) -> f32 {
    let forward = camera.forward();
    // Someone who looks straight down has the upper edge of the screen in front.
    match forward.y < STRAIGHT_DOWN {
        true => angle(*camera.up()),
        false => angle(*forward),
    }
}

/// Knows how fast everyone is.
struct Speeds {
    /// Has where everyone was, and where they are a step later.
    places: [Vec<Someone>; 2],
}

impl Speeds {
    fn measure(opened: &Opened, moment: Duration) -> Self {
        // At the very start, speeds come from the first steps after it.
        let first = moment.saturating_sub(STEP);
        Speeds {
            places: [first, first + STEP].map(|moment| everyone(opened, moment)),
        }
    }

    /// Returns the speed of someone in meters per second.
    fn of(&self, player: PlayerId) -> f32 {
        let [before, after] = self.places.each_ref().map(|people| {
            let someone = people.iter().find(|someone| someone.player == player);
            someone.map(|someone| someone.place)
        });
        let way = before.zip(after).map(|(from, to)| from.distance(to));
        way.unwrap_or_default() / STEP.as_secs_f32()
    }
}

/// Looks at what everyone does.
pub(crate) fn look(
    opened: Option<Res<Opened>>,
    playback: Res<Playback>,
    crowd: Res<Crowd>,
    camera: Single<&Transform, With<View>>,
    time: Res<Time<Real>>,
    mut now: ResMut<Now>,
) {
    let Some(opened) = opened else {
        return;
    };
    let moment = opened.known(playback.moment);
    let north = ahead(&camera);
    let turned = ((north - now.north + 540.0).rem_euclid(360.0) - 180.0).abs();
    if !opened.is_changed() && moment == now.moment && turned < TURN {
        return;
    }
    let is_early = time.elapsed().saturating_sub(now.updated) < REFRESH;
    if playback.is_playing && is_early && !opened.is_changed() {
        return;
    }
    let speeds = Speeds::measure(&opened, playback.moment);
    let you = crowd.find(PlayerId::YOU).map(|you| you.place);
    let on_screen = |angle: f32| angle - north + 90.0;
    let people = crowd.people().iter().filter_map(|someone| {
        let doing = opened.diary.visit(someone.player, moment)?.doing(moment);
        let you = you.filter(|_| someone.player != PlayerId::YOU);
        let person = Person {
            activity: match doing.behavior {
                Behavior::Moving => Activity::Moving(speeds.of(someone.player)),
                Behavior::Still => Activity::Still {
                    time: doing.time,
                    at_least: doing.at_least,
                },
            },
            away: you.map(|you| Away {
                meters: someone.place.distance(you),
                direction: on_screen(angle(someone.place - you)),
            }),
            place: someone.place,
            facing: on_screen(someone.yaw.to_degrees()),
        };
        Some((someone.player, person))
    });
    *now = Now {
        people: people.collect(),
        moment,
        north,
        updated: time.elapsed(),
    };
}
