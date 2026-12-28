//! Compares pieces, and finds how one has to be moved to become another one.

use glam::{Affine3A, DAffine3, DMat3, DQuat, DVec3, Vec2};

use crate::mesh::Mesh;

/// Is how far a corner of a copy may be off in inches, which is about a millimeter.
const ERROR: f64 = 0.05;
/// Is how much the shape of a copy may be squeezed, which only rounding can cause.
const SQUEEZE: f64 = 0.003;
/// Is the average place of all corners with the same place in the texture.
type Point = ([i64; 2], DVec3);

/// Has all points of a piece in the order of their places in the texture.
pub(super) struct Points(Vec<Point>);

impl Points {
    /// Returns the points of a part of a mesh.
    pub(super) fn new(mesh: &Mesh, indices: &[u32]) -> Self {
        let corners = mesh.corners();
        let mut corners: Vec<Point> = indices
            .iter()
            .map(|corner| *corner as usize)
            .map(|corner| {
                let place = corners.positions[corner].as_dvec3();
                (key(corners.uvs[corner]), place)
            })
            .collect();
        corners.sort_by_key(|(uv, _)| *uv);
        let groups = corners.chunk_by(|a, b| a.0 == b.0);
        Points(groups.map(|group| (group[0].0, middle(group))).collect())
    }

    /// Returns how this piece has to be moved, turned and scaled to become the other one.
    pub(super) fn fit(&self, to: &Points) -> Option<Affine3A> {
        let (from, to) = (&self.0, &to.0);
        let is_same = from.len() == to.len() && from.iter().zip(to).all(|(a, b)| a.0 == b.0);
        if !is_same || from.is_empty() {
            return None;
        }
        let place = solve(from, to)?;
        let is_close = |(a, b): (&Point, &Point)| {
            place.transform_point3(a.1).distance_squared(b.1) < ERROR * ERROR
        };
        let mut both = from.iter().zip(to);
        both.all(is_close).then(|| place.as_affine3a())
    }
}

fn middle(points: &[Point]) -> DVec3 {
    points.iter().map(|(_, place)| *place).sum::<DVec3>() / points.len() as f64
}

/// Returns the movement with the least squares of errors, unless it stretches or mirrors.
fn solve(from: &[Point], to: &[Point]) -> Option<DAffine3> {
    let (from_middle, to_middle) = (middle(from), middle(to));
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
    Some(DAffine3::from_scale_rotation_translation(
        DVec3::splat(scale),
        turn,
        place,
    ))
}

/// Returns a place in a texture as whole numbers, which are the same for all copies.
fn key(uv: Vec2) -> [i64; 2] {
    // This is finer than a pixel of the largest textures.
    (uv * 4096.0).round().to_array().map(|part| part as i64)
}

/// Returns a number that is the same for copies, whatever the order of their triangles is.
pub(super) fn sum_of_uvs(mesh: &Mesh, indices: &[u32]) -> i64 {
    let uvs = indices
        .iter()
        .map(|corner| key(mesh.corners().uvs[*corner as usize]));
    // Any large primes spread the sums.
    uvs.fold(0, |sum, [u, v]| {
        let mixed = u.wrapping_mul(73_856_093) ^ v.wrapping_mul(19_349_663);
        sum.wrapping_add(mixed.wrapping_mul(mixed | 1))
    })
}
