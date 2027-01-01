//! Says how far the shadows of the sun reach, and which part of them each picture shows.
//!
//! This is `ShadowMapper.GetCascades` of the game, whose values are in inches.

use std::f32::consts::PI;

use bevy::light::cascade::Cascade;
use bevy::prelude::*;
use lycan_recording::METERS;
use serde::{Deserialize, Serialize};

/// Is how far inner parts look for what throws shadows, from their edge toward the sun.
const TOWARD_SUN: f32 = 4096.0;
/// Is how far the last part looks in both directions of the light.
pub(super) const EVERYTHING: f32 = 131_072.0;
/// Is how much of its picture the last part fills, which leaves room for the steps in which it moves.
const FILLED: f32 = 0.875;
/// Is in how many steps the last part moves by its own width.
const STEPS: f32 = 8.0;
/// Is how much the sizes of parts grow with their distance, where 0 makes all of them the same.
const GROWTH: f32 = 0.6875;

/// Says how good the shadows of the sun are, with the levels of the game.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Resource, Serialize, Deserialize)]
pub enum Shadows {
    /// Has a single small picture, in which plants throw no shadow.
    Low,
    /// Has shadows up to about 150 m away.
    Medium,
    /// Is what the game starts with.
    #[default]
    High,
    /// Has shadows up to about 380 m away.
    Ultra,
    /// Lets everything toward the sun throw a shadow, which the game never does.
    Whole,
}

/// Is what a level of the game means.
#[derive(Clone, Copy, Debug)]
pub(super) struct Level {
    /// Is how many parts there are.
    pub(super) parts: usize,
    /// Is how far shadows reach in the middle of the view.
    distance: f32,
    /// Is how many pixels a picture has on each side.
    pub(super) side: usize,
    /// Is how soft edges are, from 0 to 3.
    pub(super) softness: u8,
}

impl Shadows {
    /// Returns what the game does at this level, which has none for the whole map.
    pub(super) fn level(self) -> Option<Level> {
        let (parts, distance, side, softness) = match self {
            Shadows::Low => (1, 4000.0, 512, 0),
            Shadows::Medium => (2, 8000.0, 1024, 2),
            Shadows::High => (3, 15_000.0, 2048, 3),
            Shadows::Ultra => (4, 20_000.0, 2048, 3),
            Shadows::Whole => return None,
        };
        Some(Level {
            parts,
            distance,
            side,
            softness,
        })
    }
}

/// Is a ball in which a picture shows shadows.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Ball {
    /// Is how far ahead of the camera its middle is.
    ahead: f32,
    radius: f32,
}

impl Level {
    /// Returns all parts for a camera at this place, with the light turned like this.
    pub(super) fn cascades(
        &self,
        clip: &Mat4,
        view: &GlobalTransform,
        light: Quat,
    ) -> Vec<Cascade> {
        let balls = self.balls(clip);
        let last = balls.len() - 1;
        let parts = balls.into_iter().enumerate().map(|(i, ball)| {
            let middle = view.translation() / METERS + view.forward() * ball.ahead;
            let middle = light.inverse() * middle;
            // A single part is like the inner ones.
            let (width, begin, depth, near) = if i < last || last == 0 {
                let width = ball.radius * 2.0;
                let pixel = width / self.side as f32;
                let begin = ball.radius + TOWARD_SUN;
                let near = (middle.xy() / pixel).floor() * pixel;
                (width, begin, begin + ball.radius, near.extend(middle.z))
            } else {
                let width = ball.radius * 2.0 / FILLED;
                let step = width / STEPS;
                // Moving in steps along the light too lets this part stay while the camera moves a bit.
                let near = (middle / step).round() * step;
                (width, EVERYTHING, EVERYTHING * 2.0, near)
            };
            let near = near + Vec3::Z * begin;
            cascade(light, near * METERS, vec2(width, depth) * METERS, self.side)
        });
        parts.collect()
    }

    /// Returns where each part has shadows, for a camera with this projection.
    fn balls(&self, clip: &Mat4) -> Vec<Ball> {
        let [x, y] = [clip.x_axis.x, clip.y_axis.y].map(f32::recip);
        let wide = x * x + y * y;
        let far = self.reach(wide, y);
        let count = self.parts as f32;
        let split = |i: usize| {
            let share = (i + 1) as f32 / count;
            let even = 1.0 + (far - 1.0) * share;
            GROWTH * far.powf(share) + (1.0 - GROWTH) * even
        };
        let ball = |i: usize| {
            if i > 0 && i + 1 == self.parts {
                return Ball {
                    ahead: 0.0,
                    radius: far,
                };
            }
            let ends = [i.checked_sub(1).map_or(1.0, split), split(i)];
            let ahead = f32::midpoint(ends[0], ends[1]);
            let radii = ends.map(|end| ((end - ahead).powi(2) + end * end * wide).sqrt());
            // Sizes that are no odd numbers keep edges still.
            let radius = (radii[0].max(radii[1]) * 16.0).ceil() / 16.0;
            Ball { ahead, radius }
        };
        (0..self.parts).map(ball).collect()
    }

    /// Returns how far shadows reach, which is less for a wide view.
    fn reach(&self, wide: f32, high: f32) -> f32 {
        let all = 1.0 + wide;
        let push = 0.45 * (1.0 - 2.0 * high.atan() / PI).clamp(0.0, 1.0);
        let rest = 1.0 - push;
        let root = (-all * push * push + all * rest * rest + push * push).sqrt();
        self.distance * (root + push) / all
    }
}

/// Returns a part whose depth begins at `near`, which is in the space of the light, with its width and its depth.
fn cascade(light: Quat, near: Vec3, size: Vec2, side: usize) -> Cascade {
    let world_from_light = Mat4::from_quat(light);
    let clip_from_cascade = Mat4::from_cols(
        Vec4::X * 2.0 / size.x,
        Vec4::Y * 2.0 / size.x,
        Vec4::Z / size.y,
        vec4(0.0, 0.0, 1.0, 1.0),
    );
    let cascade_from_world = Mat4::from_translation(-near) * world_from_light.transpose();
    Cascade {
        world_from_cascade: world_from_light * Mat4::from_translation(near),
        clip_from_cascade,
        clip_from_world: clip_from_cascade * cascade_from_world,
        texel_size: size.x / side as f32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Returns the projection of a camera that sees this many degrees from side to side.
    fn clip(angle: f32) -> Mat4 {
        let wide = (angle.to_radians() / 2.0).tan();
        Mat4::from_scale(vec3(wide.recip(), 16.0 / 9.0 / wide, 1.0))
    }

    fn light() -> Quat {
        let sun = Transform::IDENTITY.looking_to(-super::super::light::SUN, Vec3::Y);
        sun.rotation
    }

    #[test]
    fn parts_are_as_large_as_in_the_game() {
        let cases: [(Shadows, f32, &[(f32, f32)]); 5] = [
            (
                Shadows::High,
                60.0,
                &[(600.0, 996.0), (1957.0, 1952.0), (0.0, 11_360.0)],
            ),
            (
                Shadows::High,
                90.0,
                &[(448.0, 1120.0), (1471.0, 2418.0), (0.0, 8451.0)],
            ),
            (Shadows::Low, 60.0, &[(1515.0, 2514.0)]),
            (Shadows::Medium, 60.0, &[(501.0, 831.0), (0.0, 6059.0)]),
            (
                Shadows::Ultra,
                60.0,
                &[
                    (597.0, 989.0),
                    (1822.0, 1742.0),
                    (3471.0, 3144.0),
                    (0.0, 15_147.0),
                ],
            ),
        ];
        for (shadows, angle, expected) in cases {
            let balls = shadows.level().unwrap().balls(&clip(angle));
            assert_eq!(balls.len(), expected.len());
            for (ball, (ahead, radius)) in balls.iter().zip(expected) {
                let is_same =
                    (ball.ahead - ahead).abs() < 2.0 && (ball.radius - radius).abs() < 2.0;
                assert!(is_same, "{shadows:?} at {angle}° has {balls:?}");
            }
        }
    }

    #[test]
    fn shadows_start_near_enough_for_their_part() {
        let level = Shadows::High.level().unwrap();
        let view = Transform::from_xyz(1.0, 2.0, 3.0).looking_to(Vec3::X, Vec3::Y);
        let parts = level.cascades(&clip(60.0), &view.into(), light());
        let ball = level.balls(&clip(60.0))[0];
        let middle = view.translation + Vec3::X * ball.ahead * METERS;
        let toward_sun = light() * Vec3::Z;
        for (way, depth) in [(ball.radius + TOWARD_SUN, 1.0), (-ball.radius, 0.0)] {
            let end = middle + toward_sun * way * METERS;
            let found = parts[0].clip_from_world.project_point3(end);
            assert!((found.z - depth).abs() < 1e-3, "{found} is not at {depth}");
            // It only moves by whole pixels.
            assert!(found.xy().abs().max_element() < 2.0 / 2048.0 + 1e-4);
        }
    }

    #[test]
    fn the_last_part_moves_in_large_steps() {
        let level = Shadows::High.level().unwrap();
        let last = |at: Vec3| {
            let view = Transform::from_translation(at).looking_to(Vec3::X, Vec3::Y);
            let parts = level.cascades(&clip(60.0), &view.into(), light());
            parts.last().unwrap().clip_from_world
        };
        // The middle of a step is far from the next one.
        assert_eq!(last(Vec3::ZERO), last(Vec3::splat(10.0)));
        assert_ne!(last(Vec3::ZERO), last(Vec3::splat(100.0)));
        // All of its ball stays in the picture.
        let far = level.balls(&clip(60.0))[2].radius * METERS;
        for at in [Vec3::ZERO, Vec3::splat(30.0), vec3(-70.0, 20.0, 45.0)] {
            for side in [Vec3::X, Vec3::Y, Vec3::NEG_X, Vec3::NEG_Y] {
                let edge = last(at).project_point3(at + light() * side * far);
                assert!(edge.xy().abs().max_element() < 1.001, "{edge}");
            }
        }
    }
}
