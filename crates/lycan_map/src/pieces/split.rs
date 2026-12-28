//! Splits large meshes, so that hidden parts of them can be left out.

use glam::Affine3A;

use super::{Group, Place};
use crate::cut::Area;
use crate::mesh::Mesh;

/// Is the most triangles of a part.
pub(super) const MOST: usize = 2000;

/// Splits a mesh in the middle of its longest side until all parts are small enough.
pub(super) fn split(mut mesh: Mesh, places: &[Place], groups: &mut Vec<Group>) {
    if mesh.is_empty() {
        return;
    }
    let area = Area::around(mesh.corners().positions.iter().copied());
    if mesh.len() > MOST {
        let axis = (area.high - area.low).max_position();
        for half in halves(&mesh, axis) {
            split(half, places, groups);
        }
        return;
    }
    let middle = area.middle();
    mesh.shift(-middle);
    let from_middle = Affine3A::from_translation(middle);
    let places = places.iter().map(|place| Place {
        turn: place.turn * from_middle,
        ..*place
    });
    groups.push(Group {
        mesh,
        places: places.collect(),
    });
}

/// Returns two meshes with half of the triangles each, on both sides along an axis.
fn halves(mesh: &Mesh, axis: usize) -> [Mesh; 2] {
    let mut triangles = mesh.triangles().to_vec();
    let at = |triangle: &[u32; 3]| -> f32 {
        let places = mesh.places(triangle);
        places.iter().map(|place| place[axis]).sum()
    };
    let half = triangles.len() / 2;
    triangles.select_nth_unstable_by(half, |a, b| at(a).total_cmp(&at(b)));
    let (low, high) = triangles.split_at(half);
    [low, high].map(|half| mesh.corners().part(half.iter().flatten().copied()))
}
