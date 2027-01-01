//! Closes solid shapes where a wall cut them open.

use std::collections::{BTreeMap, HashMap};

use glam::Vec3;

use super::Wall;
use crate::mesh::{Corners, Mesh};

/// Is a place as a key, because corners at the same place can differ in their texture.
type Key = [u32; 3];

fn key(place: Vec3) -> Key {
    place.to_array().map(f32::to_bits)
}

/// Puts lids on all shapes that a wall opened.
pub(super) fn close(mesh: &mut Mesh, wall: &Wall) {
    let edges = cut_edges(mesh, wall);
    let rings = Rings::find(mesh, &edges);
    let edges = edges.into_iter();
    let edges: Vec<_> = edges
        .filter_map(|edge| Some((edge, rings.number(mesh, edge[0])?)))
        .collect();
    let mut rims = vec![Corners::default(); rings.count];
    for (edge, ring) in &edges {
        rims[*ring].push(mesh.corners(), edge[0] as usize);
    }
    let middles: Vec<u32> = rims
        .iter()
        .map(|rim| mesh.push_average(rim, wall.normal))
        .collect();
    for (edge, ring) in edges {
        let [a, b] = edge.map(|corner| mesh.push_facing(corner, wall.normal));
        let middle = middles[ring];
        let [from, to, center] = mesh.places(&[a, b, middle]);
        let is_outward = (to - from).cross(center - from).dot(wall.normal) > 0.0;
        mesh.push_triangle(if is_outward {
            [a, b, middle]
        } else {
            [b, a, middle]
        });
    }
}

/// Returns the edges of triangles that lie in a wall.
fn cut_edges(mesh: &Mesh, wall: &Wall) -> Vec<[u32; 2]> {
    // Corners that a cut made are only as close to the wall as rounding lets them be.
    let least = wall.distance.abs() * f32::EPSILON * 4.0;
    let mut edges = Vec::new();
    for triangle in mesh.triangles() {
        let places = mesh.places(triangle);
        for i in 0..3 {
            let next = (i + 1) % 3;
            let ends = [places[i], places[next]];
            let is_cut = ends.iter().all(|place| wall.over(*place).abs() <= least);
            if is_cut && key(ends[0]) != key(ends[1]) {
                edges.push([triangle[i], triangle[next]]);
            }
        }
    }
    edges
}

/// Has the rings that edges form.
///
/// Leaves are cut into lines, and only shapes with an inside into rings.
struct Rings {
    /// Has the number of the ring for each place, or nothing for one on a line.
    numbers: HashMap<Key, Option<usize>>,
    count: usize,
}

impl Rings {
    fn find(mesh: &Mesh, edges: &[[u32; 2]]) -> Self {
        // The same mesh gets the same lids each time, because these have an order.
        let mut next: BTreeMap<Key, Vec<Key>> = BTreeMap::new();
        for edge in edges {
            let [a, b] = edge.map(|corner| key(mesh.corners().positions[corner as usize]));
            next.entry(a).or_default().push(b);
            next.entry(b).or_default().push(a);
        }
        let mut rings = Rings {
            numbers: HashMap::new(),
            count: 0,
        };
        for start in next.keys() {
            if !rings.numbers.contains_key(start) {
                rings.follow(*start, &next);
            }
        }
        rings
    }

    /// Follows all edges from a place on, and gives the places a number if they form a ring.
    fn follow(&mut self, start: Key, next: &BTreeMap<Key, Vec<Key>>) {
        let mut found = vec![start];
        let mut open = vec![start];
        let mut is_closed = true;
        self.numbers.insert(start, None);
        while let Some(place) = open.pop() {
            let others = &next[&place];
            is_closed &= others.len() == 2;
            for other in others {
                if !self.numbers.contains_key(other) {
                    self.numbers.insert(*other, None);
                    found.push(*other);
                    open.push(*other);
                }
            }
        }
        if is_closed {
            let numbered = found.into_iter().map(|place| (place, Some(self.count)));
            self.numbers.extend(numbered);
            self.count += 1;
        }
    }

    /// Returns the ring that a corner is on.
    fn number(&self, mesh: &Mesh, corner: u32) -> Option<usize> {
        let place = mesh.corners().positions[corner as usize];
        self.numbers.get(&key(place)).copied().flatten()
    }
}
