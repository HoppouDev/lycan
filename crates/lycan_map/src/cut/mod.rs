//! Cuts meshes at the walls and the top of a box.

mod halve;
mod lid;

use glam::Vec3;

use self::halve::halve;
use self::lid::close;
use crate::mesh::Mesh;

/// Is the part of a map that is always shown.
///
/// What is outside of it would only be in the way for someone who looks from there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    /// Is its lowest corner.
    pub low: Vec3,
    /// Is its highest corner.
    pub high: Vec3,
}

/// Says where something is.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Side {
    Inside,
    Outside,
    Across,
}

impl Default for Area {
    fn default() -> Self {
        Area::EVERYWHERE
    }
}

impl Area {
    /// Is an area without any end.
    pub const EVERYWHERE: Area = Area {
        low: Vec3::NEG_INFINITY,
        high: Vec3::INFINITY,
    };

    /// Returns the smallest area around these places.
    pub(crate) fn around(places: impl IntoIterator<Item = Vec3>) -> Area {
        let nothing = Area {
            low: Vec3::INFINITY,
            high: Vec3::NEG_INFINITY,
        };
        places.into_iter().fold(nothing, |area, place| Area {
            low: area.low.min(place),
            high: area.high.max(place),
        })
    }

    pub(crate) fn middle(&self) -> Vec3 {
        self.low.midpoint(self.high)
    }

    /// Returns where something with this size is.
    pub(crate) fn side(&self, other: &Area) -> Side {
        if other.low.cmpge(self.low).all() && other.high.cmple(self.high).all() {
            Side::Inside
        } else if other.low.cmpge(self.high).any() || other.high.cmple(self.low).any() {
            Side::Outside
        } else {
            Side::Across
        }
    }

    /// Cuts a mesh into what is inside and what is not.
    ///
    /// Solid shapes get a lid where they are cut, because one could look into them there.
    pub(crate) fn cut(&self, mesh: &Mesh) -> [Mesh; 2] {
        let mut inside = mesh.clone();
        let mut outside = Mesh::default();
        for (i, axis) in Vec3::AXES.into_iter().enumerate() {
            // Nothing is under the ground, so there is no cut at the bottom.
            let walls = [(-axis, -self.low[i]), (axis, self.high[i])];
            let walls = walls.map(|(normal, distance)| Wall { normal, distance });
            for wall in walls.into_iter().skip(usize::from(axis == Vec3::Z)) {
                if !wall.distance.is_finite() {
                    continue;
                }
                let [mut kept, removed] = halve(&inside, &wall);
                close(&mut kept, &wall);
                inside = kept;
                outside.append(&removed);
            }
        }
        [inside, outside]
    }
}

/// Is a wall without any end.
struct Wall {
    /// Points to the side that is cut off.
    normal: Vec3,
    /// Is how far it is from the middle of the map, in the direction of its normal.
    distance: f32,
}

impl Wall {
    /// Returns how far a place is on the side that is cut off.
    fn over(&self, place: Vec3) -> f32 {
        place.dot(self.normal) - self.distance
    }
}

#[cfg(test)]
mod tests {
    use glam::Vec2;

    use super::*;
    use crate::mesh::Corners;
    use crate::mesh::tests::{area_of, tube};

    #[test]
    fn a_cut_trunk_is_closed_on_top() {
        let trunk = tube(12, 10.0, 4.0);
        let walls = Area {
            high: Vec3::new(f32::INFINITY, f32::INFINITY, 6.0),
            ..Area::EVERYWHERE
        };
        let [inside, outside] = walls.cut(&trunk);
        assert!(
            inside
                .corners()
                .positions
                .iter()
                .all(|place| place.z <= 6.0001)
        );
        assert!(
            outside
                .corners()
                .positions
                .iter()
                .all(|place| place.z >= 5.9999)
        );
        // The lid is a regular polygon, and everything else is what was there before.
        let lid = 12.0 / 2.0 * 16.0 * (std::f32::consts::TAU / 12.0).sin();
        let total = area_of(&trunk) + lid;
        assert!((area_of(&inside) + area_of(&outside) - total).abs() < 0.01);
        for triangle in inside.triangles() {
            let [a, b, c] = inside.places(triangle);
            if [a, b, c].iter().all(|place| place.z > 5.999) {
                assert!((b - a).cross(c - a).z > 0.0);
            }
        }
    }

    #[test]
    fn a_trunk_at_the_corner_of_the_area_is_closed_on_both_sides() {
        let walls = Area {
            high: Vec3::new(1.5, f32::INFINITY, 6.0),
            ..Area::EVERYWHERE
        };
        // A shape can only be closed after a cut if it was closed before.
        let mut trunk = tube(12, 10.0, 4.0);
        for (normal, distance) in [(Vec3::NEG_Z, 0.0), (Vec3::Z, 10.0)] {
            close(&mut trunk, &Wall { normal, distance });
        }
        let [inside, _] = walls.cut(&trunk);
        for normal in [Vec3::X, Vec3::Z] {
            let is_lid = |corners: &[u32; 3]| {
                let mut corners = corners.iter().map(|corner| *corner as usize);
                corners.all(|corner| inside.corners().normals[corner] == normal)
            };
            let mut triangles = inside.triangles().iter();
            assert!(triangles.any(is_lid), "there is no lid to {normal}");
        }
    }

    #[test]
    fn a_seam_in_the_texture_does_not_keep_a_trunk_open() {
        // Each triangle has corners of its own, in the opposite order for every second one.
        let trunk = tube(12, 10.0, 3.7);
        let mut loose = Corners::default();
        let mut indices = Vec::new();
        for (i, triangle) in trunk.triangles().iter().enumerate() {
            let first = loose.positions.len() as u32;
            let is_reversed = i % 2 == 1;
            let turn = |corner: usize| if is_reversed { 2 - corner } else { corner };
            for corner in [0, 1, 2].map(turn) {
                loose.push(trunk.corners(), triangle[corner] as usize);
            }
            indices.extend([0, 1, 2].map(|corner| first + turn(corner) as u32));
        }
        let loose = Mesh::new(loose, indices);
        let walls = Area {
            high: Vec3::new(f32::INFINITY, f32::INFINITY, 6.3),
            ..Area::EVERYWHERE
        };
        let [inside, _] = walls.cut(&loose);
        let is_lid = |triangle: &&[u32; 3]| {
            let places = inside.places(triangle);
            places.iter().all(|place| place.z > 6.299)
        };
        assert_eq!(inside.triangles().iter().filter(is_lid).count(), 24);
    }

    #[test]
    fn a_cut_leaf_stays_open() {
        let corners = Corners {
            positions: vec![Vec3::ZERO, Vec3::X, Vec3::Z],
            normals: vec![Vec3::Y; 3],
            tangents: Vec::new(),
            uvs: vec![Vec2::ZERO; 3],
            colors: Vec::new(),
        };
        let leaf = Mesh::new(corners, vec![0, 1, 2]);
        let walls = Area {
            high: Vec3::splat(0.5),
            ..Area::EVERYWHERE
        };
        let [inside, outside] = walls.cut(&leaf);
        assert!((area_of(&inside) + area_of(&outside) - 0.5).abs() < 1e-6);
        assert!(
            inside
                .corners()
                .positions
                .iter()
                .all(|place| place.max_element() <= 0.5)
        );
    }
}
