//! Prepares meshes, so that as little as possible has to be drawn.
//!
//! The game merges large parts of a map into a few meshes.
//! Drawing a rock once for all places where it lies takes far less memory, and only small pieces can
//! be left out when they are hidden.

mod connected;
mod copies;
mod fit;
mod simpler;
mod split;
mod thinner;

use glam::Affine3A;

pub(crate) use self::copies::{Copies, take_apart};
pub(crate) use self::simpler::simpler;
use self::split::split;
pub(crate) use self::thinner::thinner;
use crate::cut::{Area, Side};
use crate::mesh::Mesh;
use crate::shape::Placement;

/// Is a mesh with all places where it stands.
#[derive(Clone, Debug, Default)]
pub(crate) struct Group {
    /// Has its triangles around the middle.
    pub(crate) mesh: Mesh,
    pub(crate) places: Vec<Place>,
}

impl Group {
    /// Returns all places of the mesh, which gets this number as a shape.
    ///
    /// `belongs` returns the object to which a copy or piece with a number belongs, and whether it throws a shadow.
    pub(crate) fn placements(
        &self,
        shape: usize,
        belongs: impl Fn(Option<usize>) -> (Option<usize>, bool),
    ) -> impl Iterator<Item = Placement> {
        self.places.iter().map(move |at| {
            let (scale, turn, place) = at.turn.to_scale_rotation_translation();
            let (object, casts_shadow) = belongs(at.number);
            Placement {
                shape,
                place,
                turn,
                scale,
                object,
                is_outside: at.is_outside,
                casts_shadow,
            }
        })
    }
}

/// Is where a mesh stands.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Place {
    pub(crate) turn: Affine3A,
    /// Is where the whole copy or piece stands that the mesh is a part of.
    pub(crate) whole: Affine3A,
    /// Counts the places of a mesh, or the pieces of one that is there once.
    ///
    /// The smallest pieces are together, and have none.
    pub(crate) number: Option<usize>,
    is_outside: bool,
}

/// Prepares a mesh that stands in some places, so that as little as possible has to be drawn.
pub(crate) fn arrange(mesh: &Mesh, places: &[Affine3A], area: &Area) -> Vec<Group> {
    let mut groups = Vec::new();
    match places {
        // A mesh that is there once is often made of many things.
        [place] => {
            let mesh = mesh.turned(*place);
            for Copies { triangles, places } in take_apart(&mesh) {
                let piece = mesh.corners().part(triangles.into_iter().flatten());
                stand(&piece, &places, area, &mut groups);
            }
        }
        _ => {
            let places: Vec<_> = places.iter().copied().zip((0..).map(Some)).collect();
            stand(mesh, &places, area, &mut groups);
        }
    }
    groups
}

/// Cuts copies that are partly outside, and splits the mesh of all others.
fn stand(mesh: &Mesh, places: &[(Affine3A, Option<usize>)], area: &Area, groups: &mut Vec<Group>) {
    let mut whole = Vec::new();
    for &(ref place, number) in places {
        // Meshes that are cut or mirrored are only there once.
        let once = |is_outside| Place {
            turn: Affine3A::IDENTITY,
            whole: *place,
            number,
            is_outside,
        };
        let corners = mesh.corners().positions.iter();
        let around = Area::around(corners.map(|at| place.transform_point3(*at)));
        let side = area.side(&around);
        if side == Side::Across {
            let halves = area.cut(&mesh.turned(*place));
            for (half, is_outside) in halves.into_iter().zip([false, true]) {
                split(half, &[once(is_outside)], groups);
            }
            continue;
        }
        let is_outside = side == Side::Outside;
        // Mirrored triangles would be seen from the wrong side.
        match place.matrix3.determinant() > 0.0 {
            true => whole.push(Place {
                turn: *place,
                whole: *place,
                number,
                is_outside,
            }),
            false => split(mesh.turned(*place), &[once(is_outside)], groups),
        }
    }
    if !whole.is_empty() {
        split(mesh.clone(), &whole, groups);
    }
}

#[cfg(test)]
mod tests {
    use glam::{Quat, Vec3};

    use super::split::MOST;
    use super::*;
    use crate::mesh::tests::tube;

    fn place(scale: f32, turn: f32, place: Vec3) -> Affine3A {
        let turn = Quat::from_rotation_z(turn) * Quat::from_rotation_x(turn);
        Affine3A::from_scale_rotation_translation(Vec3::splat(scale), turn, place)
    }

    /// Returns a shape without any symmetry, whose triangles start with another one.
    fn rock(first: usize) -> Mesh {
        let (mut corners, mut indices) = tube(40, 10.0, 4.0).into_parts();
        for (i, place) in corners.positions.iter_mut().enumerate() {
            place.x += place.y * 0.3 + if i < 7 { 2.0 } else { 0.0 };
        }
        indices.rotate_left(3 * first);
        Mesh::new(corners, indices)
    }

    #[test]
    fn turned_rocks_are_copies_of_one_shape() {
        let places = [
            place(1.0, 0.0, Vec3::ZERO),
            place(2.0, 1.0, Vec3::new(5000.0, 0.0, 0.0)),
            place(0.5, 4.0, Vec3::new(0.0, -9000.0, 300.0)),
        ];
        let mirror = Affine3A::from_scale_rotation_translation(
            Vec3::new(-1.0, 1.0, 1.0),
            Quat::IDENTITY,
            Vec3::new(0.0, 900.0, 0.0),
        );
        let mut merged = Mesh::default();
        for (i, place) in places.iter().chain([&mirror]).enumerate() {
            merged.append(&rock(i).turned(*place));
        }
        // A leaf is too small to be a copy.
        let leaf = place(1.0, 0.0, Vec3::splat(70.0));
        merged.append(&tube(3, 1.0, 1.0).turned(leaf));
        let groups = arrange(&merged, &[Affine3A::IDENTITY], &Area::EVERYWHERE);

        let mut counts: Vec<_> = groups
            .iter()
            .map(|g| (g.mesh.len(), g.places.len()))
            .collect();
        counts.sort_unstable();
        assert_eq!(counts, [(6, 1), (80, 1), (80, 3)]);
        // Each rock has a number of its own, and the leaf has none.
        let numbers = groups.iter().flat_map(|group| &group.places);
        let mut numbers: Vec<_> = numbers.map(|place| place.number).collect();
        numbers.sort_unstable();
        assert_eq!(numbers, [None, Some(0), Some(1), Some(2), Some(3)]);
        // All corners are where they were.
        let mut corners: Vec<Vec3> = Vec::new();
        for group in &groups {
            for place in &group.places {
                corners.extend(&group.mesh.turned(place.turn).corners().positions);
            }
        }
        assert_eq!(corners.len(), merged.corners().positions.len());
        for corner in &merged.corners().positions {
            assert!(
                corners.iter().any(|other| other.distance(*corner) < 0.05),
                "{corner}"
            );
        }
    }

    #[test]
    fn tiny_rocks_are_no_copies_of_large_ones() {
        let mut merged = rock(0);
        merged.append(&rock(1).turned(place(0.05, 1.0, Vec3::X * 900.0)));
        let pieces = take_apart(&merged);
        let counts: Vec<_> = pieces.iter().map(|piece| piece.places.len()).collect();
        assert_eq!(counts, [1, 1]);
    }

    #[test]
    fn large_shapes_become_small_parts() {
        let groups = arrange(
            &tube(5000, 10.0, 400.0),
            &[Affine3A::IDENTITY; 2],
            &Area::EVERYWHERE,
        );
        assert!(
            groups
                .iter()
                .all(|group| group.mesh.len() <= MOST && group.places.len() == 2)
        );
        assert_eq!(
            groups.iter().map(|group| group.mesh.len()).sum::<usize>(),
            10_000
        );
    }

    #[test]
    fn only_copies_at_the_edge_are_cut() {
        let area = Area {
            low: Vec3::splat(-100.0),
            high: Vec3::splat(100.0),
        };
        let places = [0.0, 95.0, 500.0].map(|z| place(1.0, 0.0, Vec3::new(0.0, 0.0, z)));
        let groups = arrange(&tube(40, 10.0, 4.0), &places, &area);
        let inside = groups
            .iter()
            .filter(|group| group.places.iter().any(|place| !place.is_outside));
        for group in inside {
            for place in group.places.iter().filter(|place| !place.is_outside) {
                let turned = group.mesh.turned(place.turn);
                assert!(
                    turned
                        .corners()
                        .positions
                        .iter()
                        .all(|place| place.z < 100.01)
                );
            }
        }
        let mut counts: Vec<_> = groups.iter().map(|group| group.places.len()).collect();
        counts.sort_unstable();
        assert_eq!(counts, [1, 1, 2]);
    }
}
