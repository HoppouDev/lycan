//! Takes meshes apart, and finds pieces that are copies of each other.
//!
//! The game merges large parts of a map into a few meshes. Drawing a rock once for all places where
//! it lies takes far less memory, and only small pieces can be left out when they are hidden.

use std::collections::HashMap;
use std::iter;

use glam::{Affine3A, DAffine3, DMat3, DQuat, DVec3, Vec2, Vec3};

use crate::Far;
use crate::cut::{Area, Side};
use crate::model::Mesh;

/// Is the least triangles of a piece that is searched for copies.
///
/// Smaller ones are merged, because a copy takes more memory and time than they do.
const LEAST: usize = 64;
/// Is the most triangles of a part, so that hidden parts of large shapes can be left out.
const MOST: usize = 2000;
/// Is how far a corner of a copy may be off in inches, which is about a millimeter.
const ERROR: f64 = 0.05;
/// Is how much the shape of a copy may be squeezed, which only rounding can cause.
const SQUEEZE: f64 = 0.003;
/// Is how many different pieces with the same texture places are compared with another one.
const MOST_ALIKE: usize = 8;
/// Is from how many inches on half of the layers of fuzz are enough.
///
/// They are 1 cm apart, which is less than a pixel from 17 m on when the view is 1412 pixels high.
const THINNER: f32 = 670.0;
/// Is the least layers of fuzz, because rocks show through fewer where they reach into it.
const LEAST_LAYERS: usize = 8;

/// Is a mesh with all places where it stands.
#[derive(Clone, Debug, Default)]
pub(crate) struct Group {
    /// Has its triangles around the middle.
    pub(crate) mesh: Mesh,
    pub(crate) places: Vec<Place>,
}

/// Is where a mesh stands.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Place {
    pub(crate) turn: Affine3A,
    pub(crate) is_outside: bool,
}

/// Prepares a mesh that stands in some places, so that as little as possible has to be drawn.
pub(crate) fn arrange(mesh: &Mesh, places: &[Affine3A], area: &Area) -> Vec<Group> {
    let mut groups = Vec::new();
    match places {
        // A mesh that is there once is often made of many things.
        [place] => {
            for (mesh, places) in take_apart(&turned(mesh, *place)) {
                stand(&mesh, &places, area, &mut groups);
            }
        }
        _ => stand(mesh, places, area, &mut groups),
    }
    groups
}

/// Cuts copies that are partly outside, and splits the mesh of all others.
fn stand(mesh: &Mesh, places: &[Affine3A], area: &Area, groups: &mut Vec<Group>) {
    let mut whole = Vec::new();
    for place in places {
        let turned = || turned(mesh, *place);
        let around = Area::around(mesh.positions.iter().map(|at| place.transform_point3(*at)));
        let side = area.side(&around);
        if side == Side::Across {
            let halves = area.cut(&turned());
            for (half, is_outside) in halves.into_iter().zip([false, true]) {
                let turn = Affine3A::IDENTITY;
                split(half, &[Place { turn, is_outside }], groups);
            }
            continue;
        }
        let is_outside = side == Side::Outside;
        // Mirrored triangles would be seen from the wrong side.
        match place.matrix3.determinant() > 0.0 {
            true => whole.push(Place {
                turn: *place,
                is_outside,
            }),
            false => {
                let turn = Affine3A::IDENTITY;
                split(turned(), &[Place { turn, is_outside }], groups);
            }
        }
    }
    if !whole.is_empty() {
        split(mesh.clone(), &whole, groups);
    }
}

/// Returns a mesh at another place.
fn turned(mesh: &Mesh, place: Affine3A) -> Mesh {
    let mut mesh = mesh.clone();
    let normals = place.matrix3.inverse().transpose();
    for at in &mut mesh.positions {
        *at = place.transform_point3(*at);
    }
    for normal in &mut mesh.normals {
        *normal = (normals * *normal).normalize_or(Vec3::Z);
    }
    if place.matrix3.determinant() < 0.0 {
        for corners in mesh.indices.as_chunks_mut::<3>().0 {
            corners.swap(1, 2);
        }
    }
    mesh
}

/// Splits a mesh in the middle of its longest side until all parts are small enough.
fn split(mesh: Mesh, places: &[Place], groups: &mut Vec<Group>) {
    if mesh.is_empty() {
        return;
    }
    let area = Area::around(mesh.positions.iter().copied());
    if mesh.len() > MOST {
        let axis = (area.high - area.low).max_position();
        let mut triangles = mesh.indices.as_chunks::<3>().0.to_vec();
        let at = |corners: &[u32; 3]| -> f32 {
            corners
                .iter()
                .map(|corner| mesh.positions[*corner as usize][axis])
                .sum()
        };
        let half = triangles.len() / 2;
        triangles.select_nth_unstable_by(half, |a, b| at(a).total_cmp(&at(b)));
        for half in [&triangles[..half], &triangles[half..]] {
            split(
                mesh.part(half.as_flattened().iter().copied()),
                places,
                groups,
            );
        }
        return;
    }
    let middle = area.middle();
    let mut mesh = mesh;
    for place in &mut mesh.positions {
        *place -= middle;
    }
    let move_ = Affine3A::from_translation(middle);
    let places = places.iter().map(|place| Place {
        turn: place.turn * move_,
        ..*place
    });
    groups.push(Group {
        mesh,
        places: places.collect(),
    });
}

/// Returns all different pieces of a mesh, with the places of their copies.
///
/// The smallest pieces are together in one mesh.
fn take_apart(mesh: &Mesh) -> Vec<(Mesh, Vec<Affine3A>)> {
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
        let points = points(mesh, indices);
        let others = alike.entry(key).or_default();
        let copy = others.iter().take(MOST_ALIKE);
        let copy = copy
            .into_iter()
            .find_map(|other| Some((other.found, fit(&other.points, &points)?)));
        match copy {
            Some((number, place)) => found[number].1.push(place),
            None => {
                others.push(Piece {
                    points,
                    found: found.len(),
                });
                found.push((mesh.part(indices.iter().copied()), vec![Affine3A::IDENTITY]));
            }
        }
    }
    let small = mesh.part(small.into_iter().flatten());
    found.push((small, vec![Affine3A::IDENTITY]));
    found
}

/// Returns meshes with half and a quarter of the layers of fuzz.
///
/// Corners have as red how far outside their layer is.
pub(crate) fn thinner(mesh: &Mesh) -> Vec<Far> {
    if mesh.colors.is_empty() {
        return Vec::new();
    }
    let layer = |corner: u32| (mesh.colors[corner as usize].x * 255.0).round() as u32;
    let triangles = mesh.indices.as_chunks::<3>().0;
    let mut layers: Vec<u32> = triangles.iter().map(|corners| layer(corners[0])).collect();
    layers.sort_unstable();
    layers.dedup();
    let counts = iter::successors(Some(layers.len() / 2), |count| Some(count / 2));
    let counts = counts.take_while(|count| *count >= LEAST_LAYERS);
    let from = iter::successors(Some(THINNER), |from| Some(from * 2.0));
    let less = |count: usize| {
        // The innermost and the outermost layer always stay.
        let kept: Vec<u32> = (0..count)
            .map(|i| layers[i * (layers.len() - 1) / (count - 1)])
            .collect();
        let triangles = triangles
            .iter()
            .filter(|corners| kept.contains(&layer(corners[0])));
        mesh.part(triangles.flatten().copied())
    };
    let meshes = counts.map(less);
    meshes
        .zip(from)
        .map(|(mesh, from)| Far { mesh, from })
        .collect()
}

/// Is a piece that others are compared with.
struct Piece {
    points: Points,
    /// Is its number in the list of different pieces.
    found: usize,
}

/// Returns the triangles of each piece that hangs together.
fn connected(mesh: &Mesh) -> Vec<Vec<[u32; 3]>> {
    // Corners at the same place can differ in their texture.
    let mut numbers = HashMap::with_capacity(mesh.positions.len());
    let places = mesh.positions.iter().map(|place| {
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
    let triangles = mesh.indices.as_chunks::<3>().0;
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

/// Returns a place in a texture as whole numbers, which are the same for all copies.
fn key(uv: Vec2) -> [i64; 2] {
    // This is finer than a pixel of the largest textures.
    (uv * 4096.0).round().to_array().map(|part| part as i64)
}

/// Returns a number that is the same for copies, whatever the order of their triangles is.
fn sum_of_uvs(mesh: &Mesh, indices: &[u32]) -> i64 {
    let uvs = indices.iter().map(|corner| key(mesh.uvs[*corner as usize]));
    // Any large primes spread the sums.
    uvs.fold(0, |sum, [u, v]| {
        let mixed = u.wrapping_mul(73_856_093) ^ v.wrapping_mul(19_349_663);
        sum.wrapping_add(mixed.wrapping_mul(mixed | 1))
    })
}

/// Is the average place of all corners with the same place in the texture.
type Point = ([i64; 2], DVec3);
/// Has all points of a piece in the order of their places in the texture.
type Points = Vec<Point>;

fn points(mesh: &Mesh, indices: &[u32]) -> Points {
    let mut corners: Vec<_> = indices
        .iter()
        .map(|corner| {
            (
                key(mesh.uvs[*corner as usize]),
                mesh.positions[*corner as usize].as_dvec3(),
            )
        })
        .collect();
    corners.sort_by_key(|(uv, _)| *uv);
    let groups = corners.chunk_by(|a, b| a.0 == b.0);
    let average = |group: &[(_, DVec3)]| {
        group.iter().map(|(_, place)| *place).sum::<DVec3>() / group.len() as f64
    };
    groups.map(|group| (group[0].0, average(group))).collect()
}

/// Returns how a piece has to be moved, turned and scaled to become the other one.
fn fit(from: &Points, to: &Points) -> Option<Affine3A> {
    let is_same = from.len() == to.len() && from.iter().zip(to).all(|(a, b)| a.0 == b.0);
    if !is_same || from.is_empty() {
        return None;
    }
    let middle = |points: &Points| {
        points.iter().map(|(_, place)| *place).sum::<DVec3>() / points.len() as f64
    };
    let (from_middle, to_middle) = (middle(from), middle(to));
    // This solves for the matrix with the least squares of errors.
    let product = |a: DVec3, b: DVec3| DMat3::from_cols(a * b.x, a * b.y, a * b.z);
    let mut both = DMat3::ZERO;
    let mut own = DMat3::ZERO;
    for ((_, a), (_, b)) in from.iter().zip(to) {
        both += product(b - to_middle, a - from_middle);
        own += product(a - from_middle, a - from_middle);
    }
    let matrix = both * own.inverse();
    let scale = matrix.determinant().cbrt();
    let turn = matrix * (1.0 / scale);
    // Mirrored, stretched and flat pieces are no copies, and the last ones have no inverse.
    let is_turned = scale > 0.0 && (turn * turn.transpose()).abs_diff_eq(DMat3::IDENTITY, SQUEEZE);
    if !is_turned {
        return None;
    }
    let turn = DQuat::from_mat3(&turn).normalize();
    let place = to_middle - turn * (from_middle * scale);
    let place = DAffine3::from_scale_rotation_translation(DVec3::splat(scale), turn, place);
    let is_close = |(a, b): (&Point, &Point)| {
        place.transform_point3(a.1).distance_squared(b.1) < ERROR * ERROR
    };
    from.iter()
        .zip(to)
        .all(is_close)
        .then(|| place.as_affine3a())
}

#[cfg(test)]
pub(crate) mod tests {
    use std::f32::consts::TAU;

    use glam::{Quat, Vec4};

    use super::*;

    /// Returns a round wall without a bottom or a top.
    pub(crate) fn tube(sides: u32, height: f32, radius: f32) -> Mesh {
        let mut mesh = Mesh::default();
        for i in 0..=sides {
            let share = i as f32 / sides as f32;
            // The last corners are where the first ones are, at the other end of the texture.
            let out = Vec2::from_angle(TAU * (share % 1.0));
            for z in [0.0, 1.0] {
                mesh.positions.push((out * radius).extend(z * height));
                mesh.normals.push(out.extend(0.0));
                mesh.uvs.push(Vec2::new(share, z));
            }
        }
        for i in 0..sides {
            let [a, b, c, d] = [0, 1, 2, 3].map(|corner| 2 * i + corner);
            mesh.indices.extend([a, c, d, a, d, b]);
        }
        mesh
    }

    /// Returns the sum of the sizes of all triangles.
    pub(crate) fn area_of(mesh: &Mesh) -> f32 {
        let triangles = mesh.indices.as_chunks::<3>().0.iter();
        let areas = triangles.map(|corners| {
            let [a, b, c] = corners.map(|corner| mesh.positions[corner as usize]);
            (b - a).cross(c - a).length() / 2.0
        });
        areas.sum()
    }

    fn place(scale: f32, turn: f32, place: Vec3) -> Affine3A {
        let turn = Quat::from_rotation_z(turn) * Quat::from_rotation_x(turn);
        Affine3A::from_scale_rotation_translation(Vec3::splat(scale), turn, place)
    }

    /// Returns a shape without any symmetry, whose triangles start with another one.
    fn rock(first: usize) -> Mesh {
        let mut rock = tube(40, 10.0, 4.0);
        for (i, place) in rock.positions.iter_mut().enumerate() {
            place.x += place.y * 0.3 + if i < 7 { 2.0 } else { 0.0 };
        }
        rock.indices.rotate_left(3 * first);
        rock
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
            merged.append(&turned(&rock(i), *place));
        }
        // A leaf is too small to be a copy.
        merged.append(&turned(
            &tube(3, 1.0, 1.0),
            place(1.0, 0.0, Vec3::splat(70.0)),
        ));
        let groups = arrange(&merged, &[Affine3A::IDENTITY], &Area::EVERYWHERE);

        let mut counts: Vec<_> = groups
            .iter()
            .map(|g| (g.mesh.len(), g.places.len()))
            .collect();
        counts.sort_unstable();
        assert_eq!(counts, [(6, 1), (80, 1), (80, 3)]);
        // All corners are where they were.
        let mut corners: Vec<Vec3> = Vec::new();
        for group in &groups {
            for place in &group.places {
                corners.extend(turned(&group.mesh, place.turn).positions);
            }
        }
        assert_eq!(corners.len(), merged.positions.len());
        for corner in &merged.positions {
            assert!(
                corners.iter().any(|other| other.distance(*corner) < 0.05),
                "{corner}"
            );
        }
    }

    #[test]
    fn fuzz_has_fewer_layers_far_away() {
        let mut fuzz = Mesh::default();
        for i in 0..32_u8 {
            let mut layer = tube(4, 1.0, 1.0 + f32::from(i));
            layer.colors = vec![Vec4::splat(f32::from(i) / 31.0); layer.positions.len()];
            fuzz.append(&layer);
        }
        let far = thinner(&fuzz);
        let sizes: Vec<_> = far
            .iter()
            .map(|far| (far.mesh.len() / 8, far.from))
            .collect();
        assert_eq!(sizes, [(16, THINNER), (8, 2.0 * THINNER)]);
        for far in far {
            let reds = || far.mesh.colors.iter().map(|color| color.x);
            assert_eq!(reds().fold(1.0, f32::min), 0.0);
            assert_eq!(reds().fold(0.0, f32::max), 1.0);
        }
        assert_eq!(thinner(&tube(4, 1.0, 1.0)), []);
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
                let turned = turned(&group.mesh, place.turn);
                assert!(turned.positions.iter().all(|place| place.z < 100.01));
            }
        }
        let mut counts: Vec<_> = groups.iter().map(|group| group.places.len()).collect();
        counts.sort_unstable();
        assert_eq!(counts, [1, 1, 2]);
    }
}
