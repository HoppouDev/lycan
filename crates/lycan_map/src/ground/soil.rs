//! Knows how high the painted ground is, and where it is soft enough for prints.

use glam::{Affine3A, Vec2, Vec3};

/// Has the shape of the ground, and where sand or mud covers it.
#[derive(Clone, Debug, PartialEq)]
pub struct Soil {
    /// Is how many samples there are on each side.
    pub(super) side: usize,
    /// Is how long each side is in inches.
    pub(super) size: f32,
    pub(super) heights: Vec<f32>,
    /// Says for each sample whether feet leave prints.
    pub(super) is_soft: Vec<bool>,
    /// Is where the corner of the ground is.
    pub(super) place: Affine3A,
}

impl Soil {
    /// Returns the place on the ground below or above another one, and its direction, if feet leave prints there.
    #[must_use]
    pub fn print(&self, place: Vec3) -> Option<[Vec3; 2]> {
        let cell = self.size / self.side as f32;
        let at = self.place.inverse().transform_point3(place).truncate() / cell;
        let is_there = at.min_element() >= 0.0 && at.max_element() < self.side as f32;
        let number = |at: Vec2| at.x as usize + at.y as usize * self.side;
        if !is_there || !self.is_soft[number(at)] {
            return None;
        }
        // A sample is the middle of a cell.
        let last = (self.side - 1) as f32;
        let at = (at - 0.5).clamp(Vec2::ZERO, Vec2::splat(last));
        let low = at.floor().min(Vec2::splat(last - 1.0));
        let share = at - low;
        let [a, b, c, d] = [Vec2::ZERO, Vec2::X, Vec2::Y, Vec2::ONE]
            .map(|corner| self.heights[number(low + corner)]);
        let height = (a + (b - a) * share.x) * (1.0 - share.y) + (c + (d - c) * share.x) * share.y;
        let slope = Vec2::new(b - a + d - c, c - a + d - b) / (2.0 * cell);
        let normal = self.place.transform_vector3((-slope).extend(1.0));
        let found = ((at + 0.5) * cell).extend(height);
        let found = self.place.transform_point3(found);
        Some([found, normal.normalize_or(Vec3::Z)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prints_lie_on_soft_slopes() {
        // It rises to the east by 5 inches for each 10, and only its western half is soft.
        let soil = Soil {
            side: 4,
            size: 40.0,
            heights: (0..16).map(|i| (i % 4) as f32 * 5.0).collect(),
            is_soft: (0..16).map(|i| i % 4 < 2).collect(),
            place: Affine3A::from_translation(Vec3::new(100.0, 0.0, 7.0)),
        };
        let [place, normal] = soil.print(Vec3::new(110.0, 20.0, 50.0)).unwrap();
        assert!(
            place.abs_diff_eq(Vec3::new(110.0, 20.0, 9.5), 1e-4),
            "{place}"
        );
        let expected = Vec3::new(-0.5, 0.0, 1.0).normalize();
        assert!(normal.abs_diff_eq(expected, 1e-4), "{normal}");
        assert_eq!(soil.print(Vec3::new(130.0, 20.0, 0.0)), None);
        assert_eq!(soil.print(Vec3::new(99.0, 20.0, 0.0)), None);
    }
}
