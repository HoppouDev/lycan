//! Finds the triangles that hang together.

use std::collections::HashMap;

use crate::mesh::Mesh;

/// Returns the triangles of each piece that hangs together.
pub(super) fn connected(mesh: &Mesh) -> Vec<Vec<[u32; 3]>> {
    // Corners at the same place can differ in their texture.
    let positions = &mesh.corners().positions;
    let mut numbers = HashMap::with_capacity(positions.len());
    let places = positions.iter().map(|place| {
        let count = numbers.len();
        *numbers
            .entry(place.to_array().map(f32::to_bits))
            .or_insert(count)
    });
    let places: Vec<usize> = places.collect();
    let mut roots: Vec<usize> = (0..numbers.len()).collect();
    let root = |roots: &mut [usize], mut at: usize| {
        while roots[at] != at {
            // This makes the way shorter for the next one.
            roots[at] = roots[roots[at]];
            at = roots[at];
        }
        at
    };
    let triangles = mesh.triangles();
    for corners in triangles {
        let [a, b, c] = corners.map(|corner| root(&mut roots, places[corner as usize]));
        let least = a.min(b).min(c);
        for other in [a, b, c] {
            roots[other] = least;
        }
    }
    let mut pieces: Vec<Vec<[u32; 3]>> = Vec::new();
    let mut known = HashMap::new();
    for corners in triangles {
        let root = root(&mut roots, places[corners[0] as usize]);
        let piece = *known.entry(root).or_insert_with(|| {
            pieces.push(Vec::new());
            pieces.len() - 1
        });
        pieces[piece].push(*corners);
    }
    pieces
}
