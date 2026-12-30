//! Takes meshes apart, and finds pieces that are copies of each other.

use std::collections::HashMap;

use glam::Affine3A;

use super::connected::connected;
use super::fit::{Points, sum_of_uvs};
use crate::mesh::Mesh;

/// Is the least triangles of a piece that is searched for copies.
///
/// Smaller ones are merged, because a copy takes more memory and time than they do.
const LEAST: usize = 64;
/// Is how many different pieces with the same texture places are compared with another one.
const MOST_ALIKE: usize = 8;
/// Is a piece that others are compared with.
struct Piece {
    points: Points,
    /// Is its number in the list of different pieces.
    found: usize,
}

/// Returns all different pieces of a mesh, with the places of their copies.
///
/// The smallest pieces are together in one mesh, which is the last one and may be empty.
pub(super) fn take_apart(mesh: &Mesh) -> Vec<(Mesh, Vec<Affine3A>)> {
    let mut small = Vec::new();
    let mut alike: HashMap<_, Vec<Piece>> = HashMap::new();
    let mut found: Vec<(Mesh, Vec<Affine3A>)> = Vec::new();
    for triangles in connected(mesh) {
        if triangles.len() < LEAST {
            small.extend(triangles);
            continue;
        }
        let indices = triangles.as_flattened();
        let key = (triangles.len(), sum_of_uvs(mesh, indices));
        let points = Points::new(mesh, indices);
        let others = alike.entry(key).or_default();
        let copy = others.iter().take(MOST_ALIKE);
        let copy = copy
            .into_iter()
            .find_map(|other| Some((other.found, other.points.fit(&points)?)));
        match copy {
            Some((number, place)) => found[number].1.push(place),
            None => {
                others.push(Piece {
                    points,
                    found: found.len(),
                });
                found.push((
                    mesh.corners().part(indices.iter().copied()),
                    vec![Affine3A::IDENTITY],
                ));
            }
        }
    }
    let small = mesh.corners().part(small.into_iter().flatten());
    found.push((small, vec![Affine3A::IDENTITY]));
    found
}
