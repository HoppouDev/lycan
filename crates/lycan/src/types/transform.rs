//! Mirrors the types that place an object and turn it.

use glam::{EulerRot, Quat, Vec3};
use mat::bytemuck::{Pod, Zeroable};

/// Holds a quaternion as x, y, z and w.
// `Quat` itself is aligned to 16 bytes, which the game's structs are not.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
#[bytemuck(crate = "mat::bytemuck")]
pub(crate) struct Rotation(pub(crate) [f32; 4]);

impl Rotation {
    /// Returns which way this faces, in degrees from -180 to 180 with 0 along +x and 90 along +y.
    pub(crate) fn yaw(self) -> f32 {
        Quat::from(self).to_euler(EulerRot::ZYX).0.to_degrees()
    }

    /// Returns how far this is turned down and then rolled to the right, in degrees.
    pub(crate) fn tilt(self) -> [f32; 2] {
        let (_, pitch, roll) = Quat::from(self).to_euler(EulerRot::ZYX);
        [pitch, roll].map(f32::to_degrees)
    }
}

impl From<Rotation> for Quat {
    fn from(rotation: Rotation) -> Self {
        Quat::from_array(rotation.0)
    }
}

/// Holds a view direction in degrees.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
#[bytemuck(crate = "mat::bytemuck")]
pub(crate) struct Angles {
    pub(crate) pitch: f32,
    pub(crate) yaw: f32,
    pub(crate) roll: f32,
}

/// Places, scales and turns an object, relative to its parent or to the world.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
#[bytemuck(crate = "mat::bytemuck")]
pub(crate) struct Transform {
    pub(crate) position: Vec3,
    pub(crate) scale: Vec3,
    pub(crate) rotation: Rotation,
}

impl Transform {
    /// Leaves an object where its parent is.
    pub(crate) const IDENTITY: Self = Transform {
        position: Vec3::ZERO,
        scale: Vec3::ONE,
        rotation: Rotation([0.0, 0.0, 0.0, 1.0]),
    };

    /// Turns a transform relative to this one into one relative to its parent.
    pub(crate) fn apply(&self, child: &Self) -> Self {
        let rotation = Quat::from(self.rotation);
        Transform {
            position: rotation * (child.position * self.scale) + self.position,
            scale: self.scale * child.scale,
            rotation: Rotation((rotation * Quat::from(child.rotation)).to_array()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yaw_is_that_of_the_camera_in_the_game() {
        // The game had turned its camera by 453.125 degrees, which is a full circle and 93.125.
        let camera = Rotation([0.247_977_11, -0.234_807_95, -0.682_469_4, -0.646_226]);
        let yaw = camera.yaw();
        assert!((yaw - 93.125).abs() < 1e-3, "{yaw}");
    }

    #[test]
    fn yaw_is_kept_when_looking_straight_down() {
        let down = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        let turned = Quat::from_rotation_z(2.0) * down;
        let yaw = Rotation(turned.to_array()).yaw();
        assert!((yaw - 2f32.to_degrees()).abs() < 1e-3, "{yaw}");
    }

    #[test]
    fn a_seat_scales_turns_and_moves_the_player() {
        let quarter_turn_left = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        let seat = Transform {
            position: Vec3::new(10.0, 20.0, 30.0),
            scale: Vec3::splat(2.0),
            rotation: Rotation(quarter_turn_left.to_array()),
        };
        let player = Transform {
            position: Vec3::new(1.0, 0.0, 5.0),
            ..Transform::IDENTITY
        };
        let got = seat.apply(&player);
        let position = Vec3::new(10.0, 22.0, 40.0);
        assert!(got.position.abs_diff_eq(position, 1e-4), "{got:?}");
        let forward = Quat::from(got.rotation) * Vec3::X;
        assert!(forward.abs_diff_eq(Vec3::Y, 1e-6), "{got:?}");
    }
}
