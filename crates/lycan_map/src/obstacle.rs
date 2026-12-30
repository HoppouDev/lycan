//! Has the forms that things of a map collide with, which are often simpler than what they look like.

use std::collections::BTreeSet;
use std::f32::consts::TAU;
use std::sync::Arc;

use bytemuck::cast;
use glam::{Quat, Vec3};
use heatel::kv3::Value;

use crate::error::Error;
use crate::kv3::{self, list, number, numbers};
use crate::model::physics::Solid;
use crate::resource::Resource;

/// Is how many lines a circle has.
const PARTS: u32 = 32;

/// Is something that others bump into, or that notices them.
#[derive(Clone, Debug, PartialEq)]
pub struct Obstacle {
    /// Is its form.
    pub form: Form,
    /// Says whether it only notices who is in it, and nobody bumps into it.
    pub is_trigger: bool,
}

/// Is the form of an obstacle.
#[derive(Clone, Debug, PartialEq)]
pub enum Form {
    /// Is a form of its own, seen from its object in inches.
    Own(Arc<Wire>),
    /// Is the same as what is shown of its object.
    Shown,
}

/// Has the edges of a form.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wire {
    /// Are the places where edges end.
    pub corners: Vec<Vec3>,
    /// Has the numbers of both corners of each edge.
    pub edges: Vec<[u32; 2]>,
}

impl Wire {
    /// Adds the edges of triangles, each of which gets there once.
    ///
    /// Triangles with corners that are not there are left out.
    pub fn add_triangles(
        &mut self,
        corners: impl IntoIterator<Item = Vec3>,
        triangles: impl IntoIterator<Item = [u32; 3]>,
    ) {
        let first = self.corners.len() as u32;
        self.corners.extend(corners);
        let end = self.corners.len() as u32 - first;
        let mut edges = BTreeSet::new();
        for [a, b, c] in triangles {
            if [a, b, c].iter().all(|corner| *corner < end) {
                edges.extend([[a, b], [b, c], [c, a]].map(|[a, b]| [a.min(b), a.max(b)]));
            }
        }
        let edges = edges.into_iter();
        self.edges
            .extend(edges.map(|edge| edge.map(|corner| corner + first)));
    }

    /// Adds a line through some places.
    fn add_line(&mut self, places: impl Iterator<Item = Vec3>) {
        let first = self.corners.len() as u32;
        self.corners.extend(places);
        let end = self.corners.len() as u32;
        self.edges.extend((first + 1..end).map(|to| [to - 1, to]));
    }

    /// Adds a part of a circle that starts at `side` from its middle and turns around an axis.
    fn add_arc(&mut self, middle: Vec3, side: Vec3, axis: Vec3, share: f32) {
        let parts = (PARTS as f32 * share) as u32;
        self.add_line((0..=parts).map(|part| {
            let angle = part as f32 / PARTS as f32 * TAU;
            middle + Quat::from_axis_angle(axis, angle) * side
        }));
    }

    /// Returns the edges of a simple form.
    pub(crate) fn of(solid: &Solid) -> Self {
        let mut wire = Wire::default();
        match *solid {
            Solid::Box { center, size } => {
                let side = |corner: u32, axis: u32| (corner >> axis & 1) as f32 - 0.5;
                wire.corners.extend((0..8).map(|corner| {
                    let sides = [0, 1, 2].map(|axis| side(corner, axis));
                    center + Vec3::from(sides) * size
                }));
                let edges = (0..8).flat_map(|corner| [1, 2, 4].map(|axis| [corner, corner | axis]));
                wire.edges.extend(edges.filter(|[from, to]| from != to));
            }
            Solid::Capsule {
                ends: [start, end],
                radius,
            } => {
                let axis = (end - start).normalize_or(Vec3::Z);
                let side = axis.any_orthonormal_vector() * radius;
                let other = axis.cross(side);
                for side in [side, other] {
                    let around = axis.cross(side).normalize_or(Vec3::X);
                    // Each goes once around the whole form.
                    wire.add_arc(end, side, -around, 0.5);
                    wire.add_arc(start, -side, -around, 0.5);
                    if start != end {
                        wire.add_line([start + side, end + side].into_iter());
                        wire.add_line([start - side, end - side].into_iter());
                    }
                }
                wire.add_arc(start, side, axis, 1.0);
                if start != end {
                    wire.add_arc(end, side, axis, 1.0);
                }
            }
        }
        wire
    }

    /// Reads the edges of all forms of a model, which are none if nothing collides with it.
    pub(crate) fn read(file: &Resource) -> Result<Self, Error> {
        let Ok(block) = file.block("PHYS") else {
            return Ok(Wire::default());
        };
        let data = kv3::read(block)?;
        let mut wire = Wire::default();
        let parts = list(&data, "m_parts").iter();
        for shapes in parts.filter_map(|part| part.get("m_rnShape")) {
            // Nothing on a map has these.
            if ["m_spheres", "m_capsules"]
                .iter()
                .any(|name| !list(shapes, name).is_empty())
            {
                return Err(Error::Unknown("shape"));
            }
            for mesh in list(shapes, "m_meshes") {
                let part = |name| mesh.get("m_Mesh")?.get(name);
                let parts = part("m_Vertices").zip(part("m_Triangles"));
                let is_known = parts.and_then(|(corners, sides)| wire.add_mesh(corners, sides));
                is_known.ok_or(Error::Unknown("mesh"))?;
            }
            for hull in list(shapes, "m_hulls") {
                wire.add_hull(hull).ok_or(Error::Unknown("hull"))?;
            }
        }
        Ok(wire)
    }

    fn add_mesh(&mut self, places: &Value, triangles: &Value) -> Option<()> {
        let Value::Blob(triangles) = triangles else {
            return None;
        };
        let (triangles, rest) = triangles.as_chunks::<12>();
        let triangles = triangles.iter().map(|part| cast::<_, [u32; 3]>(*part));
        self.add_triangles(corners(places)?, triangles);
        rest.is_empty().then_some(())
    }

    fn add_hull(&mut self, hull: &Value) -> Option<()> {
        let hull = hull.get("m_Hull")?;
        // Newer files have something else in `m_Vertices`.
        let places = hull.get("m_VertexPositions");
        let places = corners(places.or(hull.get("m_Vertices"))?)?;
        let (first, count) = (self.corners.len() as u32, places.len());
        self.corners.extend(places);
        let halves = list(hull, "m_Edges");
        for (i, half) in halves.iter().enumerate() {
            let twin = number(half, "m_nTwin")?;
            let origin = |half| number(half, "m_nOrigin").filter(|corner| *corner < count);
            let ends = [origin(half)?, origin(halves.get(twin)?)?];
            // Each edge is there twice, once in each direction.
            if i < twin {
                self.edges.push(ends.map(|corner| corner as u32 + first));
            }
        }
        Some(())
    }
}

/// Reads places, which are bytes or lists of numbers.
fn corners(value: &Value) -> Option<Vec<Vec3>> {
    if let Value::Blob(bytes) = value {
        let (places, rest) = bytes.as_chunks::<12>();
        let places = places.iter().map(|part| cast::<_, [f32; 3]>(*part));
        let places: Vec<_> = places.map(Vec3::from_array).collect();
        return (rest.is_empty() && places.iter().all(|place| place.is_finite())).then_some(places);
    }
    let places = value.as_array()?.iter().map(numbers::<3>);
    places.map(|place| place.map(Vec3::from_array)).collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::kv3::tests::write;
    use crate::resource::tests::{Packing, file};

    #[test]
    fn edges_that_triangles_share_are_there_once() {
        let mut wire = Wire::default();
        let corners = [Vec3::ZERO, Vec3::X, Vec3::Y, Vec3::ONE];
        for _ in 0..2 {
            wire.add_triangles(corners, [[0, 1, 2], [2, 1, 3], [0, 1, 9]]);
        }
        assert_eq!(wire.corners.len(), 8);
        let expected = [[0, 1], [0, 2], [1, 2], [1, 3], [2, 3]];
        assert_eq!(wire.edges[..5], expected);
        assert_eq!(wire.edges[5..], expected.map(|edge| edge.map(|c| c + 4)));
    }

    #[test]
    fn boxes_have_twelve_edges() {
        let size = Vec3::new(2.0, 4.0, 6.0);
        let center = Vec3::new(1.0, 0.0, 0.0);
        let wire = Wire::of(&Solid::Box { center, size });
        assert_eq!(wire.edges.len(), 12);
        let lengths = wire.edges.iter().map(|edge| {
            let [from, to] = edge.map(|corner| wire.corners[corner as usize]);
            from.distance(to)
        });
        assert_eq!(lengths.sum::<f32>(), 4.0 * (2.0 + 4.0 + 6.0));
        let high = wire.corners.iter().copied().reduce(Vec3::max);
        assert_eq!(high, Some(center + size / 2.0));
    }

    #[test]
    fn all_corners_of_a_capsule_are_as_far_from_its_line() {
        for end in [0.0, 10.0] {
            let ends = [Vec3::ZERO, Vec3::new(0.0, end, 0.0)];
            let wire = Wire::of(&Solid::Capsule { ends, radius: 3.0 });
            for corner in &wire.corners {
                let nearest = Vec3::new(0.0, corner.y.clamp(0.0, end), 0.0);
                assert!((corner.distance(nearest) - 3.0).abs() < 1e-4, "{corner}");
            }
            let high = wire.corners.iter().map(|corner| corner.y);
            let high = high.fold(f32::MIN, f32::max);
            assert!((high - end - 3.0).abs() < 1e-3, "{high}");
        }
    }

    #[test]
    fn meshes_are_bytes() {
        let bytes = |numbers: &[u32]| {
            let numbers = numbers.iter().flat_map(|number| number.to_le_bytes());
            Value::Blob(numbers.collect())
        };
        let places = [0.0_f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0].map(f32::to_bits);
        let mut wire = Wire::default();
        wire.add_mesh(&bytes(&places), &bytes(&[0, 1, 2])).unwrap();
        assert_eq!(wire.corners, [Vec3::ZERO, Vec3::X, Vec3::Y]);
        assert_eq!(wire.edges, [[0, 1], [0, 2], [1, 2]]);
        for broken in [&places[..8], &[f32::NAN.to_bits(); 9]] {
            assert!(wire.add_mesh(&bytes(broken), &bytes(&[])).is_none());
        }
        assert!(wire.add_mesh(&bytes(&places), &bytes(&[0, 1])).is_none());
    }

    #[test]
    fn hulls_have_each_edge_once() {
        // This is a pyramid with three sides.
        let corners = json!([
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
        ]);
        // Each corner is before the one at the other end of an edge.
        let origins = [0, 1, 0, 2, 0, 3, 1, 2, 1, 3, 2, 3];
        let read = |twin: usize| {
            let halves = origins.iter().enumerate();
            let halves = halves.map(|(i, origin)| json!({ "m_nTwin": i ^ 1, "m_nOrigin": origin }));
            let mut halves: Vec<_> = halves.collect();
            halves[0]["m_nTwin"] = twin.into();
            let hull = json!({ "m_Hull": { "m_Vertices": corners, "m_Edges": halves } });
            let data = json!({ "m_parts": [{ "m_rnShape": { "m_hulls": [hull] } }] });
            let data = write(&data, Packing::Packed);
            Wire::read(&Resource::new(file(&[("PHYS", &data)], b"")).unwrap())
        };
        let wire = read(1).unwrap();
        assert_eq!(wire.corners[3], Vec3::Z);
        let expected = [[0, 1], [0, 2], [0, 3], [1, 2], [1, 3], [2, 3]];
        assert_eq!(wire.edges, expected);
        assert!(read(99).is_err());

        let without = Resource::new(file(&[("DATA", b"")], b"")).unwrap();
        assert_eq!(Wire::read(&without).unwrap(), Wire::default());
    }
}
