//! Has places and directions for the camera.

use std::f32::consts::FRAC_PI_2;

use bevy::prelude::*;
use lycan_render::HIGH;

use crate::view::{Dimensions, span};

/// Is as near as the camera goes by itself, in meters.
pub(super) const NEAREST: f32 = 5.0;
/// Is how much room everyone needs around the middle of their place, in meters.
const ROOM: f32 = 1.5;
/// Is how much of the free space everything takes, so that nothing touches a card.
const FILLED: f32 = 0.94;
/// Is from where the camera looks at everything, because most ways are visible from there.
pub(crate) const SIDE: Vec3 = Vec3::new(-0.35, 0.75, 0.9);

/// Is where the camera is and looks.
#[derive(Clone, Copy, Debug)]
pub(super) struct Pose {
    /// Is the place in the middle of the view.
    pub(super) center: Vec3,
    pub(super) turn: Quat,
    /// Is how far away the center is. In 2D, it is from where a camera in 3D would see as much.
    pub(super) distance: f32,
}

impl Pose {
    /// Returns the pose of a camera whose middle is this far away, in a view with this height.
    pub(super) fn new(
        transform: &Transform,
        projection: &Projection,
        away: f32,
        height: f32,
    ) -> Pose {
        let distance = match projection {
            Projection::Orthographic(flat) => flat.scale * height / span(1.0),
            _ => away,
        };
        Pose {
            center: transform.translation + *transform.forward() * away,
            turn: transform.rotation,
            distance: distance.max(NEAREST),
        }
    }

    /// Returns whether the pose looks straight down with north up.
    pub(super) fn is_above(self) -> bool {
        self.turn.dot(from_above()).abs() > 1.0 - 1e-6
    }

    /// Returns a projection without perspective, for a view with this height.
    pub(super) fn flat(self, height: f32) -> Projection {
        Projection::Orthographic(OrthographicProjection {
            scale: span(self.distance) / height,
            far: 2.0 * HIGH,
            ..OrthographicProjection::default_3d()
        })
    }

    pub(super) fn transform(self) -> Transform {
        let eye = self.center + self.turn * Vec3::Z * self.distance;
        Transform::from_translation(eye).with_rotation(self.turn)
    }

    /// Looks further up by an angle, but never beyond straight up or down.
    pub(super) fn tilted(self, angle: f32) -> Pose {
        Pose {
            turn: tilted(self.turn, angle),
            ..self
        }
    }

    /// Returns the pose at another distance, which is a factor of this one.
    pub(super) fn zoomed(self, factor: f32) -> Pose {
        Pose {
            distance: (self.distance * factor).max(NEAREST),
            ..self
        }
    }

    /// Turns around the middle by an angle.
    pub(super) fn turned(self, angle: f32) -> Pose {
        Pose {
            turn: Quat::from_rotation_y(angle) * self.turn,
            ..self
        }
    }

    /// Returns the pose on the way to another one, where 1 is the end.
    pub(super) fn toward(self, other: Pose, share: f32) -> Pose {
        Pose {
            center: self.center.lerp(other.center, share),
            turn: self.turn.slerp(other.turn, share),
            // Equal factors look like an even speed.
            distance: self.distance * (other.distance / self.distance).powf(share),
        }
    }
}

/// Looks further up by an angle, but never beyond straight up or down.
pub(super) fn tilted(turn: Quat, angle: f32) -> Quat {
    // The height of the direction can't tell apart what is before and beyond straight up.
    let now = (turn * Vec3::NEG_Z).y.atan2((turn * Vec3::Y).y);
    let by = (now + angle).clamp(-FRAC_PI_2, FRAC_PI_2) - now;
    turn * Quat::from_rotation_x(by)
}

/// Returns the turn of a camera that looks straight down with north up.
pub(super) fn from_above() -> Quat {
    Transform::default()
        .looking_to(Vec3::NEG_Y, Vec3::NEG_Z)
        .rotation
}

/// Returns how far the free part of a view reaches at a distance of 1, to the side and up.
pub(super) fn slope(room: Rect, size: Vec2) -> Vec2 {
    let share = if room.is_empty() {
        Vec2::ONE
    } else {
        room.size() / size
    };
    share * size / size.y * span(1.0) / 2.0
}

/// Returns the turn of a camera that looks at everything.
pub(super) fn toward_everything(dimensions: Dimensions) -> Quat {
    match dimensions {
        Dimensions::Two => from_above(),
        Dimensions::Three => {
            Transform::from_translation(SIDE)
                .looking_at(Vec3::ZERO, Vec3::Y)
                .rotation
        }
    }
}

/// Returns where a camera is as near as it can be to see all places.
pub(super) fn everything(
    places: impl Iterator<Item = Vec3>,
    dimensions: Dimensions,
    slope: Vec2,
) -> Pose {
    let turn = toward_everything(dimensions);
    let slope = slope * FILLED;
    let to_view = turn.inverse();
    // The view ends in four planes, and each of them touches the place that is farthest out.
    let mut out = [Vec2::MIN; 2];
    let mut depth = [f32::MAX, f32::MIN];
    for place in places.map(|place| to_view * place) {
        let near = match dimensions {
            // Places don't get larger when they are nearer.
            Dimensions::Two => Vec2::ZERO,
            Dimensions::Three => slope * place.z,
        };
        out = [out[0].max(near - place.xy()), out[1].max(near + place.xy())];
        depth = [depth[0].min(place.z), depth[1].max(place.z)];
    }
    let middle = (out[1] - out[0]) / 2.0;
    // A plane that leans has to move farther to be as far away from a place.
    let room = match dimensions {
        Dimensions::Two => Vec2::ONE,
        Dimensions::Three => (slope * slope + 1.0).map(f32::sqrt),
    };
    let eye = (((out[0] + out[1]) / 2.0 + room * ROOM) / slope).max_element();
    // Turning goes around the middle of everything, and not around its nearest place.
    let center = (depth[0] + depth[1]) / 2.0;
    let distance = match dimensions {
        Dimensions::Two => eye,
        Dimensions::Three => eye - center,
    };
    Pose {
        center: turn * middle.extend(center),
        turn,
        distance: distance.max(NEAREST),
    }
}

#[cfg(test)]
mod tests {
    use bevy::camera::SubCameraView;

    use super::*;
    use crate::camera::room::shift;
    use crate::view::deep;

    #[test]
    fn tilting_stops_straight_down_with_north_up() {
        let pose = Pose {
            center: Vec3::ZERO,
            turn: Quat::IDENTITY,
            distance: 10.0,
        };
        let below = pose.tilted(-2.0);
        assert!(below.turn.angle_between(from_above()) < 0.001);
        let back = below.tilted(FRAC_PI_2);
        assert!(back.turn.angle_between(pose.turn) < 0.001);
        assert_eq!(back.center, pose.center);
    }

    #[test]
    fn uneven_steps_never_tilt_beyond_straight_up_or_down() {
        for way in [1.0, -1.0] {
            let mut turn = Quat::IDENTITY;
            for step in 0..2000 {
                // A hand never moves evenly, and sometimes goes back a little.
                let uneven = (step as f32 * 1.7).sin();
                turn = Quat::from_rotation_y(uneven * 0.05) * turn;
                turn = tilted(turn, (uneven + 0.7) * 0.05 * way).normalize();
                let up = (turn * Vec3::Y).y;
                assert!(up > -1e-4, "it is on its head after {step} steps");
            }
        }
    }

    #[test]
    fn everything_fills_the_space_between_the_cards() {
        let size = vec2(1600.0, 900.0);
        // It is much larger on one side, so its middle is not the middle of the view.
        let places = [
            vec3(-100.0, 0.0, -50.0),
            vec3(200.0, 60.0, 150.0),
            vec3(180.0, 0.0, -40.0),
            vec3(190.0, 30.0, 10.0),
        ];
        for (room, dimensions) in [
            (Rect::default(), Dimensions::Three),
            (Rect::new(376.0, 0.0, 1600.0, 796.0), Dimensions::Three),
            (Rect::new(376.0, 0.0, 1600.0, 796.0), Dimensions::Two),
            (Rect::new(1200.0, 0.0, 1600.0, 900.0), Dimensions::Two),
        ] {
            let view = SubCameraView {
                full_size: size.as_uvec2(),
                offset: shift(room, size),
                size: size.as_uvec2(),
            };
            let mut pose = everything(places.into_iter(), dimensions, slope(room, size));
            let mut projection = deep();
            if dimensions.is_flat() {
                projection = pose.flat(size.y);
                pose.distance = HIGH;
            }
            projection.update(size.x, size.y);
            let clip = projection.get_clip_from_view_for_sub(&view);
            let to_view = pose.transform().to_matrix().inverse();
            let seen = places.map(|place| {
                let place = clip.project_point3(to_view.transform_point3(place));
                (place.xy() * vec2(0.5, -0.5) + 0.5) * size
            });
            let free = match room.is_empty() {
                true => Rect::from_corners(Vec2::ZERO, size),
                false => room,
            };
            let low = seen.into_iter().reduce(Vec2::min).unwrap_or_default();
            let high = seen.into_iter().reduce(Vec2::max).unwrap_or_default();
            let filled = (high - low) / free.size();
            // Everyone also has some room around them.
            assert!(
                (FILLED - 0.02..FILLED).contains(&filled.max_element()),
                "{filled} of {room:?}"
            );
            let sides = [low - free.min, free.max - high];
            assert!(
                sides[0].min(sides[1]).min_element() > 0.0,
                "{sides:?} in {room:?}"
            );
        }
    }
}
