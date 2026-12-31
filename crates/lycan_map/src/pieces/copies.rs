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
/// Is the least size of a copy compared with the first one.
///
/// The game collides with a mesh as if it had at least a hundredth of its size, and people can make
/// copies smaller.
const SMALLEST: f32 = 0.1;
/// Is a piece that others are compared with.
struct Piece {
    points: Points,
    /// Is its number in the list of different pieces.
    found: usize,
}

/// Is a piece of a mesh with all of its copies.
#[derive(Clone, Debug)]
pub(crate) struct Copies {
    /// Has the corners of the first copy.
    pub(crate) triangles: Vec<[u32; 3]>,
    /// Are the places of all copies compared with the first one, and their numbers.
    ///
    /// The smallest pieces are together, and have none.
    pub(crate) places: Vec<(Affine3A, Option<usize>)>,
}

/// Returns all different pieces of a mesh, and the smallest ones together at the end.
pub(crate) fn take_apart(mesh: &Mesh) -> Vec<Copies> {
    let mut small = Vec::new();
    let mut alike: HashMap<_, Vec<Piece>> = HashMap::new();
    let mut found: Vec<(Vec<[u32; 3]>, Vec<Affine3A>)> = Vec::new();
    for triangles in connected(mesh) {
        if triangles.len() < LEAST {
            small.extend(triangles);
            continue;
        }
        let indices = triangles.as_flattened();
        let key = (triangles.len(), sum_of_uvs(mesh, indices));
        let points = Points::new(mesh, indices);
        let others = alike.entry(key).or_default();
        let copy = others.iter().take(MOST_ALIKE).find_map(|other| {
            let place = other.points.fit(&points)?;
            let is_large = place.matrix3.x_axis.length() >= SMALLEST;
            is_large.then_some((other.found, place))
        });
        match copy {
            Some((number, place)) => found[number].1.push(place),
            None => {
                others.push(Piece {
                    points,
                    found: found.len(),
                });
                found.push((triangles, vec![Affine3A::IDENTITY]));
            }
        }
    }
    let mut count = 0;
    let found = found.into_iter().map(|(triangles, places)| {
        let places: Vec<_> = places.into_iter().zip((count..).map(Some)).collect();
        count += places.len();
        Copies { triangles, places }
    });
    let mut found: Vec<_> = found.collect();
    if !small.is_empty() {
        found.push(Copies {
            triangles: small,
            places: vec![(Affine3A::IDENTITY, None)],
        });
    }
    found
}
