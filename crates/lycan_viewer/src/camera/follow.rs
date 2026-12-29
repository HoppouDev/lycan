//! Keeps the camera with a person.

use std::f32::consts::FRAC_PI_2;

use bevy::camera_controller::pan_orbit_camera::prelude::*;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use lycan_recording::{METERS, PlayerId};

use super::pilot::Pilot;
use super::pose::{NEAREST, Pose};
use crate::people::{Chosen, Crowd};
use crate::playback::Someone;
use crate::settings::{Settings, Viewpoint};
use crate::view::{Dimensions, View};

/// Is how high the eyes of a character are in meters.
pub(crate) const EYES: f32 = 42.0 * METERS;
/// Is how near the camera comes to someone it starts to follow, in meters.
pub(crate) const FOLLOW_DISTANCE: f32 = 14.0;

/// Finds the person whom the camera follows.
#[derive(SystemParam)]
pub(crate) struct Followed<'w> {
    settings: Res<'w, Settings>,
    chosen: Res<'w, Chosen>,
    crowd: Res<'w, Crowd>,
}

impl Followed<'_> {
    /// Returns whose eyes the camera looks out of.
    pub(crate) fn eyes(&self) -> Option<PlayerId> {
        (self.settings.viewpoint == Viewpoint::Eyes).then(|| self.player())
    }

    /// Returns whom the camera follows, which is the player who recorded when nobody is chosen.
    pub(crate) fn player(&self) -> PlayerId {
        self.chosen.last().unwrap_or(PlayerId::YOU)
    }

    /// Returns who that is, if the camera follows anyone who is there.
    pub(super) fn person(&self) -> Option<&Someone> {
        match self.settings.viewpoint {
            Viewpoint::Free => None,
            Viewpoint::Follow | Viewpoint::Eyes => self.crowd.find(self.player()),
        }
    }
}

/// Returns where the eyes of someone are.
pub(super) fn eyes(someone: &Someone) -> Vec3 {
    someone.place + Vec3::Y * EYES
}

/// Moves the camera along with a person, or into their eyes.
pub(crate) fn follow(
    followed: Followed,
    camera: Single<(&Camera, &mut Transform, &Projection, &mut PanOrbitCamera), With<View>>,
    mut pilot: ResMut<Pilot>,
) {
    let (camera, mut transform, projection, mut controller) = camera.into_inner();
    let pilot = pilot.bypass_change_detection();
    let has_eyes = followed.eyes().is_some();
    if controller.enabled_motion.orbit == has_eyes {
        controller.enabled_motion = EnabledMotion {
            pan: !has_eyes,
            orbit: !has_eyes,
            zoom: !has_eyes,
        };
    }
    if !has_eyes && let Some(before) = pilot.before.take() {
        *transform = before;
    }
    let Some(someone) = followed.person() else {
        pilot.person = None;
        return;
    };
    let last = pilot.person.replace((someone.player, someone.place));
    if has_eyes {
        pilot.let_go();
        // Whoever is followed afterwards gets the camera from where it was before.
        pilot.person = None;
        pilot.before.get_or_insert(*transform);
        let turn = Quat::from_rotation_y(someone.yaw - FRAC_PI_2);
        transform.set_if_neq(Transform::from_translation(eyes(someone)).with_rotation(turn));
        return;
    }
    if let Some((player, place)) = last
        && player == someone.player
    {
        let way = someone.place - place;
        if way != Vec3::ZERO {
            transform.translation += way;
            pilot.carry(way);
        }
        return;
    }
    let away = transform.translation.distance(eyes(someone)).max(NEAREST);
    let height = camera.logical_viewport_size().map_or(1.0, |size| size.y);
    let now = Pose::new(&transform, projection, away, height);
    // Going from one person to another keeps the distance.
    let old = last.map(|(_, place)| match Dimensions::of(camera) {
        Dimensions::Two => now.distance,
        Dimensions::Three => transform.translation.distance(place + Vec3::Y * EYES),
    });
    let goal = Pose {
        center: eyes(someone),
        distance: old.unwrap_or(FOLLOW_DISTANCE).max(NEAREST),
        ..now
    };
    pilot.shows_everything = false;
    pilot.go(now, goal);
}
