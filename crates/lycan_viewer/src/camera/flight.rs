//! Moves the camera while keys are held.

use bevy::prelude::*;
use bevy::window::RequestRedraw;
use lycan_render::HIGH;

use super::pilot::{GLIDE, Pilot};
use super::pose::Pose;
use crate::settings::{Settings, Viewpoint};
use crate::view::{Dimensions, View};

/// Is how far a held key moves the map in 2D in a second, as a part of how far away it is.
const SPEED: f32 = 1.0;
/// Is how many times faster everything moves with `Shift`.
const HURRY: f32 = 4.0;
/// Are the slowest and the fastest flight in 3D, in meters per second.
const FLIGHTS: [f32; 2] = [1.0, 500.0];
/// Is how much the wheel changes that speed, which makes each notch a quarter faster.
const THROTTLE: f32 = 0.0037;

/// Is where held keys move the view.
#[derive(Debug, Default, Resource)]
pub(crate) struct Drive {
    /// Goes to the right and ahead.
    pub(crate) way: Vec2,
    pub(crate) is_fast: bool,
}

/// Is how fast the camera flies in 3D, in meters per second.
#[derive(Debug, Resource)]
pub(crate) struct Flight(pub(super) f32);

impl Default for Flight {
    fn default() -> Self {
        Flight(25.0)
    }
}

impl Flight {
    /// Flies faster or slower by how far the wheel turned, in equal factors.
    pub(super) fn change(&mut self, by: f32) {
        let [slowest, fastest] = FLIGHTS;
        self.0 = (self.0 * (by * THROTTLE).exp()).clamp(slowest, fastest);
    }
}

/// Returns the direction to the right and ahead for a camera.
///
/// A map stays at its height, and in 3D the camera flies to where it looks.
fn heading(turn: Quat, way: Vec2, dimensions: Dimensions) -> Vec3 {
    // Two keys together must not be faster than one.
    let way = way.clamp_length_max(1.0);
    let ahead = match dimensions {
        Dimensions::Two => Vec3::Y,
        Dimensions::Three => Vec3::NEG_Z,
    };
    turn * (Vec3::X * way.x + ahead * way.y)
}

/// Moves the camera while keys for it are held.
pub(crate) fn drive(
    asked: Res<Drive>,
    flight: Res<Flight>,
    camera: Single<(&Camera, &mut Transform, &Projection), With<View>>,
    time: Res<Time<Real>>,
    mut settings: ResMut<Settings>,
    mut pilot: ResMut<Pilot>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    let (camera, mut transform, projection) = camera.into_inner();
    let Some(size) = camera.logical_viewport_size() else {
        return;
    };
    if asked.way == Vec2::ZERO {
        return;
    }
    let dimensions = Dimensions::of(camera);
    // A map moves by the same part of the window, however much of it is shown.
    let speed = match dimensions {
        Dimensions::Two => Pose::new(&transform, projection, HIGH, size.y).distance * SPEED,
        Dimensions::Three => flight.0,
    };
    let speed = speed * if asked.is_fast { HURRY } else { 1.0 };
    // Someone who is followed would stay in the middle.
    if settings.viewpoint != Viewpoint::Free {
        settings.viewpoint = Viewpoint::Free;
    }
    // Whoever leaves someone's eyes goes on from there.
    pilot.before = None;
    pilot.shows_everything = false;
    // The first frame after a pause took as long as the pause.
    let seconds = time.delta().min(GLIDE / 8).as_secs_f32();
    let by = heading(transform.rotation, asked.way, dimensions) * speed * seconds;
    transform.translation += by;
    pilot.carry(by);
    redraw.write(RequestRedraw);
}

#[cfg(test)]
mod tests {
    use std::f32::consts::FRAC_PI_2;

    use super::*;
    use crate::camera::pose::from_above;

    #[test]
    fn keys_fly_where_the_camera_looks_and_keep_a_map_at_its_height() {
        let level = Transform::default().looking_to(Vec3::X, Vec3::Y).rotation;
        let up = level * Quat::from_rotation_x(FRAC_PI_2 / 2.0);
        use Dimensions::{Three, Two};
        for (turn, way, dimensions, there) in [
            (level, Vec2::Y, Three, Vec3::X),
            (level, Vec2::X, Three, Vec3::Z),
            (up, Vec2::Y, Three, vec3(1.0, 1.0, 0.0).normalize()),
            (up, Vec2::NEG_X, Three, Vec3::NEG_Z),
            // From above, ahead is north.
            (from_above(), Vec2::Y, Two, Vec3::NEG_Z),
            (
                from_above(),
                Vec2::ONE,
                Two,
                vec3(1.0, 0.0, -1.0).normalize(),
            ),
        ] {
            let moved = heading(turn, way, dimensions);
            assert!(moved.distance(there) < 0.001, "{moved} is not {there}");
        }
    }

    #[test]
    fn the_wheel_changes_the_speed_in_equal_factors_up_to_a_limit() {
        let mut flight = Flight::default();
        let start = flight.0;
        flight.change(60.0);
        assert!((flight.0 / start - 1.25).abs() < 0.01);
        flight.change(-60.0);
        assert!((flight.0 - start).abs() < 0.001);
        flight.change(1e4);
        assert_eq!(flight.0, FLIGHTS[1]);
        flight.change(-1e5);
        assert_eq!(flight.0, FLIGHTS[0]);
    }
}
