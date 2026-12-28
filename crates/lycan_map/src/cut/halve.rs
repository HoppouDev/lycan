//! Cuts a mesh into two at a wall.

use std::cmp::Ordering;
use std::collections::HashMap;

use super::Wall;
use crate::mesh::Mesh;

/// Cuts a mesh at a wall into what is behind it, and what is where its normal points.
pub(super) fn halve(mesh: &Mesh, wall: &Wall) -> [Mesh; 2] {
    let corners = mesh.corners();
    let over = corners.positions.iter().map(|place| wall.over(*place));
    let over: Vec<f32> = over.collect();
    let mut all = corners.clone();
    let mut new = HashMap::new();
    let mut halves = [Vec::new(), Vec::new()];
    for triangle in mesh.triangles() {
        let is_over = triangle.map(|corner| over[corner as usize] > 0.0);
        if is_over[0] == is_over[1] && is_over[0] == is_over[2] {
            halves[usize::from(is_over[0])].extend(triangle);
            continue;
        }
        // One corner is alone on its side, and the triangle starts there.
        let alone = (0..3)
            .find(|i| is_over[*i] != is_over[(i + 1) % 3] && is_over[*i] != is_over[(i + 2) % 3]);
        let first = alone.unwrap_or(0);
        let [a, b, c] = [0, 1, 2].map(|i| triangle[(first + i) % 3]);
        let mut between = |from: u32, to: u32| {
            // All triangles at an edge need the same place, also when their corners have other numbers.
            let at = |corner: u32| corners.positions[corner as usize].to_array();
            let is_first = at(from).partial_cmp(&at(to)) == Some(Ordering::Less);
            let edge = if is_first { (from, to) } else { (to, from) };
            *new.entry(edge).or_insert_with(|| {
                let [from, to] = [edge.0, edge.1].map(|corner| corner as usize);
                all.push_between([from, to], over[from] / (over[from] - over[to]))
            })
        };
        let (ab, ac) = (between(a, b), between(a, c));
        halves[usize::from(is_over[first])].extend([a, ab, ac]);
        halves[usize::from(!is_over[first])].extend([ab, b, c, ab, c, ac]);
    }
    halves.map(|indices| all.part(indices))
}
