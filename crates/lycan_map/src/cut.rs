//! Cuts meshes at the walls and the top of a box.

use std::cmp::Ordering;
use std::collections::HashMap;

use glam::{Vec3, Vec4};

use crate::model::Mesh;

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
            for (normal, distance) in walls.into_iter().skip(usize::from(axis == Vec3::Z)) {
                if !distance.is_finite() {
                    continue;
                }
                let [mut kept, removed] = halve(&inside, normal, distance);
                close(&mut kept, normal, distance);
                inside = kept;
                outside.append(&removed);
            }
        }
        [inside, outside]
    }
}

/// Cuts a mesh at a wall into what is behind it, and what is where its normal points.
fn halve(mesh: &Mesh, normal: Vec3, distance: f32) -> [Mesh; 2] {
    let over: Vec<f32> = mesh
        .positions
        .iter()
        .map(|place| place.dot(normal) - distance)
        .collect();
    let mut all = mesh.clone();
    let mut new = HashMap::new();
    let mut halves = [Vec::new(), Vec::new()];
    for corners in mesh.indices.as_chunks::<3>().0 {
        let is_over = corners.map(|corner| over[corner as usize] > 0.0);
        if is_over[0] == is_over[1] && is_over[0] == is_over[2] {
            halves[usize::from(is_over[0])].extend(corners);
            continue;
        }
        // One corner is alone on its side, and the triangle starts there.
        let alone = (0..3)
            .find(|i| is_over[*i] != is_over[(i + 1) % 3] && is_over[*i] != is_over[(i + 2) % 3]);
        let first = alone.unwrap_or(0);
        let [a, b, c] = [0, 1, 2].map(|i| corners[(first + i) % 3]);
        let mut between = |from: u32, to: u32| {
            // All triangles at an edge need exactly the same place, whatever their direction is.
            // Corners at the same place can have different numbers, so the place decides.
            let at = |corner: u32| mesh.positions[corner as usize].to_array();
            let is_first = at(from).partial_cmp(&at(to)) == Some(Ordering::Less);
            let edge = if is_first { (from, to) } else { (to, from) };
            *new.entry(edge).or_insert_with(|| {
                let [from, to] = [edge.0, edge.1].map(|corner| corner as usize);
                all.mix([from, to], over[from] / (over[from] - over[to]))
            })
        };
        let (ab, ac) = (between(a, b), between(a, c));
        halves[usize::from(is_over[first])].extend([a, ab, ac]);
        halves[usize::from(!is_over[first])].extend([ab, b, c, ab, c, ac]);
    }
    halves.map(|indices| all.part(indices))
}

/// Puts lids on all shapes that a wall opened.
fn close(mesh: &mut Mesh, normal: Vec3, distance: f32) {
    let least = distance.abs() * f32::EPSILON * 4.0;
    let is_cut = |place: Vec3| (place.dot(normal) - distance).abs() <= least;
    // Corners at the same place can differ in their texture.
    let key = |place: Vec3| place.to_array().map(f32::to_bits);
    let mut edges = Vec::new();
    let mut next: HashMap<_, Vec<_>> = HashMap::new();
    for corners in mesh.indices.as_chunks::<3>().0 {
        for i in 0..3 {
            let [from, to] = [corners[i], corners[(i + 1) % 3]];
            let places = [from, to].map(|corner| mesh.positions[corner as usize]);
            let [a, b] = places.map(key);
            if places.iter().all(|place| is_cut(*place)) && a != b {
                for (from, to) in [(a, b), (b, a)] {
                    next.entry(from).or_default().push(to);
                }
                edges.push([from, to]);
            }
        }
    }
    // Leaves are cut into lines, and only shapes with an inside into rings.
    let mut rings = HashMap::new();
    let mut count = 0;
    for start in next.keys() {
        if rings.contains_key(start) {
            continue;
        }
        let mut ring = Vec::from([*start]);
        let mut open = Vec::from([*start]);
        let mut is_closed = true;
        rings.insert(*start, None);
        while let Some(place) = open.pop() {
            let others = &next[&place];
            is_closed &= others.len() == 2;
            for other in others {
                if !rings.contains_key(other) {
                    rings.insert(*other, None);
                    ring.push(*other);
                    open.push(*other);
                }
            }
        }
        if is_closed {
            rings.extend(ring.into_iter().map(|place| (place, Some(count))));
            count += 1;
        }
    }
    let mut middles = vec![(Mesh::default(), 0); count];
    let ring = |corner: u32| rings[&key(mesh.positions[corner as usize])];
    let edges: Vec<_> = edges
        .iter()
        .filter_map(|edge| Some((*edge, ring(edge[0])?)))
        .collect();
    for (edge, ring) in &edges {
        let (corners, _) = &mut middles[*ring];
        corners.push(mesh, edge[0] as usize);
    }
    for (corners, middle) in &mut middles {
        *middle = mesh.push_average(corners, normal);
    }
    for (edge, ring) in edges {
        let middle = middles[ring].1;
        let [a, b] = edge.map(|corner| {
            let from = mesh.part([corner]);
            let corner = mesh.push(&from, 0);
            mesh.normals[corner as usize] = normal;
            corner
        });
        let [from, to, center] = [a, b, middle].map(|corner| mesh.positions[corner as usize]);
        match (to - from).cross(center - from).dot(normal) > 0.0 {
            true => mesh.indices.extend([a, b, middle]),
            false => mesh.indices.extend([b, a, middle]),
        }
    }
}

impl Mesh {
    /// Adds a corner between two others, and returns its number.
    fn mix(&mut self, [from, to]: [usize; 2], share: f32) -> u32 {
        self.positions
            .push(self.positions[from].lerp(self.positions[to], share));
        let normal = self.normals[from].lerp(self.normals[to], share);
        self.normals.push(normal.normalize_or(self.normals[from]));
        self.uvs.push(self.uvs[from].lerp(self.uvs[to], share));
        if !self.colors.is_empty() {
            self.colors
                .push(self.colors[from].lerp(self.colors[to], share));
        }
        self.positions.len() as u32 - 1
    }

    /// Adds the average of all corners of another mesh, and returns its number.
    fn push_average(&mut self, corners: &Mesh, normal: Vec3) -> u32 {
        let share = 1.0 / corners.positions.len() as f32;
        self.positions
            .push(corners.positions.iter().sum::<Vec3>() * share);
        self.normals.push(normal);
        self.uvs
            .push(corners.uvs.iter().sum::<glam::Vec2>() * share);
        if !self.colors.is_empty() {
            self.colors
                .push(corners.colors.iter().sum::<Vec4>() * share);
        }
        self.positions.len() as u32 - 1
    }
}

#[cfg(test)]
mod tests {
    use glam::Vec2;

    use super::*;
    use crate::pieces::tests::{area_of, tube};

    #[test]
    fn a_cut_trunk_is_closed_on_top() {
        let trunk = tube(12, 10.0, 4.0);
        let box_ = Area {
            high: Vec3::new(f32::INFINITY, f32::INFINITY, 6.0),
            ..Area::EVERYWHERE
        };
        let [inside, outside] = box_.cut(&trunk);
        assert!(inside.positions.iter().all(|place| place.z <= 6.0001));
        assert!(outside.positions.iter().all(|place| place.z >= 5.9999));
        // The lid is a regular polygon, and everything else is what was there before.
        let lid = 12.0 / 2.0 * 16.0 * (std::f32::consts::TAU / 12.0).sin();
        let total = area_of(&trunk) + lid;
        assert!((area_of(&inside) + area_of(&outside) - total).abs() < 0.01);
        for corners in inside.indices.as_chunks::<3>().0 {
            let [a, b, c] = corners.map(|corner| inside.positions[corner as usize]);
            if [a, b, c].iter().all(|place| place.z > 5.999) {
                assert!((b - a).cross(c - a).z > 0.0);
            }
        }
    }

    #[test]
    fn a_trunk_at_the_corner_of_the_area_is_closed_on_both_sides() {
        let box_ = Area {
            high: Vec3::new(1.5, f32::INFINITY, 6.0),
            ..Area::EVERYWHERE
        };
        // A shape can only be closed after a cut if it was closed before.
        let mut trunk = tube(12, 10.0, 4.0);
        close(&mut trunk, Vec3::NEG_Z, 0.0);
        close(&mut trunk, Vec3::Z, 10.0);
        let [inside, _] = box_.cut(&trunk);
        for normal in [Vec3::X, Vec3::Z] {
            let is_lid = |corners: &[u32; 3]| {
                let mut corners = corners.iter().map(|corner| *corner as usize);
                corners.all(|corner| inside.normals[corner] == normal)
            };
            let triangles = inside.indices.as_chunks::<3>().0;
            assert!(triangles.iter().any(is_lid), "there is no lid to {normal}");
        }
    }

    #[test]
    fn a_seam_in_the_texture_does_not_keep_a_trunk_open() {
        // Each triangle has corners of its own, in the opposite order for every second one.
        let trunk = tube(12, 10.0, 3.7);
        let mut loose = Mesh::default();
        for (i, corners) in trunk.indices.as_chunks::<3>().0.iter().enumerate() {
            let mut order = [0, 1, 2];
            if i % 2 == 1 {
                order.reverse();
            }
            let first = loose.positions.len() as u32;
            for corner in order {
                loose.push(&trunk, corners[corner] as usize);
            }
            let numbers = [0, 1, 2].map(|corner| if i % 2 == 1 { 2 - corner } else { corner });
            loose.indices.extend(numbers.map(|number| first + number));
        }
        let box_ = Area {
            high: Vec3::new(f32::INFINITY, f32::INFINITY, 6.3),
            ..Area::EVERYWHERE
        };
        let [inside, _] = box_.cut(&loose);
        let lid = |corners: &&[u32; 3]| {
            corners
                .iter()
                .all(|corner| inside.positions[*corner as usize].z > 6.299)
        };
        assert_eq!(
            inside.indices.as_chunks::<3>().0.iter().filter(lid).count(),
            24
        );
    }

    #[test]
    fn a_cut_leaf_stays_open() {
        let leaf = Mesh {
            positions: vec![Vec3::ZERO, Vec3::X, Vec3::Z],
            normals: vec![Vec3::Y; 3],
            uvs: vec![Vec2::ZERO; 3],
            indices: vec![0, 1, 2],
            ..Mesh::default()
        };
        let box_ = Area {
            high: Vec3::splat(0.5),
            ..Area::EVERYWHERE
        };
        let [inside, outside] = box_.cut(&leaf);
        assert!((area_of(&inside) + area_of(&outside) - 0.5).abs() < 1e-6);
        assert!(
            inside
                .positions
                .iter()
                .all(|place| place.max_element() <= 0.5)
        );
    }
}
