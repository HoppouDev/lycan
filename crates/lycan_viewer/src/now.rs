//! Tells what everyone does at the shown moment, for all parts of the interface.

use std::time::Duration;

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use lycan_recording::{Moment, PlayerId};

use crate::camera::View;
use crate::diary::Behavior;
use crate::people::Crowd;
use crate::playback::{Playback, Someone, everyone};
use crate::recording::Opened;
use crate::words::{Activity, Away};

/// Is the time between two looks while playing.
///
/// Numbers that change more often are hard to read.
const REFRESH: Duration = Duration::from_millis(500);
/// Is over how long a speed is measured.
const STEP: Duration = Duration::from_millis(500);
/// Is how far the camera turns before arrows are updated, in degrees.
const TURN: f32 = 5.0;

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
    let forward = camera.forward();
    // Someone who looks straight down has the upper edge of the screen in front.
    let ahead = if forward.y < -0.99 {
        camera.up()
    } else {
        forward
    };
    let north = angle(*ahead);
    let turned = ((north - now.north + 540.0).rem_euclid(360.0) - 180.0).abs();
    if !opened.is_changed() && moment == now.moment && turned < TURN {
        return;
    }
    let is_early = time.elapsed().saturating_sub(now.updated) < REFRESH;
    if playback.is_playing && is_early && !opened.is_changed() {
        return;
    }
    // At the very start, speeds come from the first steps after it.
    let first = playback.moment.saturating_sub(STEP);
    let [before, after] = [first, first + STEP].map(|moment| everyone(&opened, moment));
    let you = crowd.find(PlayerId::YOU).map(|you| you.place);
    let on_screen = |angle: f32| angle - north + 90.0;
    let people = crowd.people().iter().filter_map(|someone| {
        let doing = opened.diary.visit(someone.player, moment)?.doing(moment);
        let at = |people: &[Someone]| {
            let same = people.iter().find(|other| other.player == someone.player);
            same.map(|other| other.place)
        };
        let step = at(&before)
            .zip(at(&after))
            .map(|(from, to)| from.distance(to));
        let speed = step.unwrap_or_default() / STEP.as_secs_f32();
        let way = you
            .filter(|_| someone.player != PlayerId::YOU)
            .map(|you| someone.place - you);
        let person = Person {
            activity: match doing.behavior {
                Behavior::Moving => Activity::Moving(speed),
                Behavior::Still => Activity::Still {
                    time: doing.time,
                    at_least: doing.at_least,
                },
            },
            away: way.map(|way| Away {
                meters: way.length(),
                direction: on_screen(angle(way)),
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
