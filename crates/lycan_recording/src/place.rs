//! Turns places of the game into places in the view.

use glam::{Vec3, vec3};

/// Is the length of a game unit in meters, because the game measures in inches.
pub const METERS: f32 = 0.0254;

/// Returns a place of the game in meters, with y up instead of z.
#[inline]
pub fn place(position: Vec3) -> Vec3 {
    vec3(position.x, position.z, -position.y) * METERS
}
