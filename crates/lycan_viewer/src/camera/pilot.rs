//! Plans ways for the camera, and moves it along them.

use std::time::Duration;

use bevy::camera_controller::pan_orbit_camera::prelude::*;
use bevy::prelude::*;
use bevy::window::RequestRedraw;
use lycan_recording::PlayerId;
use lycan_render::{HIGH, Rays, Terrain};

use super::follow::{FOLLOW_DISTANCE, eyes};
use super::hit::middle;
use super::pose::{NEAREST, Pose, everything, from_above, slope, toward_everything};
use super::room::Room;
use crate::people::{Chosen, Crowd};
use crate::playback::Someone;
use crate::settings::{Settings, Viewpoint};
use crate::view::{Dimensions, View, deep};
use crate::workshop::{Built, Places};

/// Is how much closer the camera comes to a place that was clicked.
const CLOSER: f32 = 0.4;
/// Is how long the camera takes for a way, which is enough to see where it goes.
pub(super) const GLIDE: Duration = Duration::from_millis(250);

/// Asks the camera to go somewhere.
#[derive(Clone, Copy, Debug, Message, PartialEq)]
pub(crate) enum Move {
    /// Shows all of a new recording at once.
    Start,
    Everything,
    /// Changes the distance by a factor.
    Zoom(f32),
    /// Changes to 2D, which looks from above with north up, or back to 3D.
    Above,
    /// Turns around what is in the middle, by an angle in degrees.
    Turn(f32),
    /// Looks further up, by an angle in degrees.
    Tilt(f32),
    /// Comes closer to a place.
    Closer(Vec3),
    /// Goes to a place, and stops at a distance from it.
    To {
        place: Vec3,
        distance: f32,
    },
}

/// Is a way that the camera takes by itself.
#[derive(Clone, Copy, Debug)]
struct Way {
    from: Pose,
    to: Pose,
    passed: Duration,
}

/// Is what the camera does by itself.
#[derive(Debug, Default, Resource)]
pub(crate) struct Pilot {
    way: Option<Way>,
    /// Is what the view shows, or will show at the end of the way.
    pub(crate) dimensions: Dimensions,
    /// Is false after the camera went somewhere else.
    pub(crate) shows_everything: bool,
    /// Is who was followed in the last frame, and where they were.
    pub(super) person: Option<(PlayerId, Vec3)>,
    /// Is where the camera was before it went into someone's eyes.
    pub(super) before: Option<Transform>,
}

impl Pilot {
    /// Leaves the camera to the user.
    pub(super) fn let_go(&mut self) {
        (self.way, self.shows_everything) = (None, false);
    }

    /// Returns the pilot of a new recording, which stays in 2D or 3D.
    pub(crate) fn start_over(&self) -> Pilot {
        Pilot {
            dimensions: self.dimensions,
            ..default()
        }
    }

    /// Goes on from someone's eyes, and returns the pose from which the camera follows them.
    fn leave_eyes(&mut self, person: &Someone, now: Pose) -> Pose {
        (self.before, self.person) = (None, Some((person.player, person.place)));
        Pose {
            center: eyes(person),
            distance: FOLLOW_DISTANCE,
            ..now
        }
    }

    /// Plans the way for a move, where `goal` is what it changes.
    fn plan(&mut self, ask: Move, now: Pose, goal: Pose, everything: impl Fn(Dimensions) -> Pose) {
        if ask == Move::Above {
            self.dimensions = self.dimensions.other();
        }
        let showed_everything = std::mem::take(&mut self.shows_everything);
        let is_everything = matches!(ask, Move::Start | Move::Everything);
        self.shows_everything = is_everything || (showed_everything && ask == Move::Above);
        let goal = match ask {
            _ if self.shows_everything => everything(self.dimensions),
            Move::Above => Pose {
                turn: toward_everything(self.dimensions),
                ..goal
            },
            Move::Zoom(factor) => goal.zoomed(factor),
            Move::Turn(angle) => goal.turned(angle.to_radians()),
            Move::Tilt(angle) => goal.tilted(angle.to_radians()),
            Move::Start | Move::Everything | Move::Closer(_) | Move::To { .. } => goal,
        };
        self.go(if ask == Move::Start { goal } else { now }, goal);
    }

    /// Moves the way of the camera along with it.
    pub(super) fn carry(&mut self, by: Vec3) {
        if let Some(way) = &mut self.way {
            way.from.center += by;
            way.to.center += by;
        }
    }

    pub(super) fn go(&mut self, from: Pose, mut to: Pose) {
        if self.dimensions.is_flat() {
            to.turn = from_above();
        }
        self.way = Some(Way {
            from,
            to,
            passed: Duration::ZERO,
        });
    }
}

/// Plans the ways that were asked for.
#[expect(
    clippy::too_many_arguments,
    reason = "Bevy gives systems everything they use as a parameter"
)]
pub(crate) fn plan(
    mut asked: MessageReader<Move>,
    camera: Single<(&Camera, &Transform, &Projection, &PanOrbitCamera, &Rays), With<View>>,
    room: Res<Room>,
    (places, built): (Option<Res<Places>>, Option<Res<Built>>),
    mut terrain: Terrain,
    crowd: Res<Crowd>,
    chosen: Res<Chosen>,
    mut settings: ResMut<Settings>,
    mut pilot: ResMut<Pilot>,
) {
    let (camera, transform, projection, controller, rays) = *camera;
    for ask in asked.read() {
        let (Some(places), Some(size)) = (&places, camera.logical_viewport_size()) else {
            continue;
        };
        // A map can't be turned.
        if pilot.dimensions.is_flat() && matches!(ask, Move::Turn(_) | Move::Tilt(_)) {
            continue;
        }
        let person = crowd.find(chosen.last().unwrap_or(PlayerId::YOU));
        let distance = match (settings.viewpoint, person) {
            (Viewpoint::Follow, Some(person)) => transform.translation.distance(eyes(person)),
            _ => middle(built.as_deref(), &mut terrain, transform, controller, rays)
                .unwrap_or(FOLLOW_DISTANCE),
        };
        let now = Pose::new(transform, projection, distance, size.y);
        // Another key press adds to a way that is not finished.
        let mut goal = pilot.way.map_or(now, |way| way.to);
        if settings.viewpoint == Viewpoint::Eyes
            && let Some(person) = person
        {
            // Moving the camera leaves their eyes, but stays with them.
            settings.viewpoint = Viewpoint::Follow;
            goal = pilot.leave_eyes(person, now);
        }
        if let Move::Closer(place) = *ask {
            settings.viewpoint = Viewpoint::Free;
            goal = closer(now, transform.translation, place, pilot.dimensions);
        }
        if let Move::To { place, distance } = *ask {
            settings.viewpoint = Viewpoint::Free;
            goal = Pose {
                center: place,
                distance,
                ..now
            };
        }
        let slope = slope(room.0, size);
        pilot.plan(*ask, now, goal, |dimensions| {
            everything(places.0.places(), dimensions, slope)
        });
    }
}

/// Returns the pose that is closer to a place, for a camera at `eye`.
fn closer(now: Pose, eye: Vec3, place: Vec3, dimensions: Dimensions) -> Pose {
    let away = match dimensions {
        Dimensions::Two => now.distance,
        Dimensions::Three => eye.distance(place),
    };
    Pose {
        center: place,
        distance: (away * CLOSER).max(NEAREST),
        ..now
    }
}

/// Moves the camera along its way.
pub(crate) fn glide(
    camera: Single<
        (
            &Camera,
            &mut Transform,
            &mut Projection,
            &mut PanOrbitCamera,
        ),
        With<View>,
    >,
    time: Res<Time<Real>>,
    mut pilot: ResMut<Pilot>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    let dimensions = pilot.dimensions;
    let Some(way) = &mut pilot.bypass_change_detection().way else {
        return;
    };
    let (camera, mut transform, mut projection, mut controller) = camera.into_inner();
    let Some(size) = camera.logical_viewport_size() else {
        return;
    };
    let share = (way.passed.as_secs_f32() / GLIDE.as_secs_f32()).min(1.0);
    let mut pose = way.from.toward(way.to, share * share * (3.0 - 2.0 * share));
    // Without perspective, nobody could see how the camera turns, so it only loses it afterwards.
    if dimensions.is_flat() && pose.is_above() {
        *projection = pose.flat(size.y);
        pose.distance = HIGH;
    } else if matches!(*projection, Projection::Orthographic(_)) {
        *projection = deep();
    }
    *transform = pose.transform();
    controller.current_motion = motion::CurrentMotion::Stationary;
    controller.last_anchor_depth = f64::from(-pose.distance);
    // The first frame after a pause took as long as the pause.
    way.passed += time.delta().min(GLIDE / 8);
    if share >= 1.0 {
        pilot.way = None;
    }
    redraw.write(RequestRedraw);
}
