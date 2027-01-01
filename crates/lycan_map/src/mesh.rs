//! Is a mesh, which can be taken apart and put together.

use glam::{Affine3A, Vec2, Vec3, Vec4};
use meshopt::SimplifyOptions;

/// Is how many of its triangles a simpler mesh has at most, or it would not be worth its memory.
const WORTH: f32 = 0.7;

/// Has the corners of triangles, with the same place in each list for the same one.
///
/// Places are in inches with z up, like everything in the game.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Corners {
    /// Are the places of all corners.
    pub positions: Vec<Vec3>,
    /// Are the directions away from the surface at each corner.
    pub normals: Vec<Vec3>,
    /// Are the directions in which the texture goes to the right, or nothing.
    ///
    /// The last number is 1 if the texture goes down along `normal × tangent`, and else -1.
    pub tangents: Vec<Vec4>,
    /// Are the places in the texture.
    pub uvs: Vec<Vec2>,
    /// Are linear colors that are multiplied with the texture, or nothing.
    pub colors: Vec<Vec4>,
    /// Are the numbers of four bones that can move each corner, or nothing.
    ///
    /// Only characters have them, whose meshes are never cut or taken apart.
    pub bones: Vec<[u16; 4]>,
    /// Are how much each of these bones moves it, or nothing.
    pub weights: Vec<[f32; 4]>,
    /// Are the changes of place and direction by each morph, for all corners.
    ///
    /// Like bones, only some characters have them.
    pub morphs: Vec<Vec<[Vec3; 2]>>,
}

impl Corners {
    /// Adds a corner of another mesh, and returns its number.
    pub(crate) fn push(&mut self, from: &Corners, corner: usize) -> u32 {
        self.positions.push(from.positions[corner]);
        self.normals.push(from.normals[corner]);
        self.tangents.extend(from.tangents.get(corner));
        self.uvs.push(from.uvs[corner]);
        self.colors.extend(from.colors.get(corner));
        self.bones.extend(from.bones.get(corner));
        self.weights.extend(from.weights.get(corner));
        self.morphs.resize(from.morphs.len(), Vec::new());
        for (own, morph) in self.morphs.iter_mut().zip(&from.morphs) {
            own.push(morph[corner]);
        }
        self.positions.len() as u32 - 1
    }

    /// Adds a corner between two others, and returns its number.
    pub(crate) fn push_between(&mut self, [from, to]: [usize; 2], share: f32) -> u32 {
        self.positions
            .push(self.positions[from].lerp(self.positions[to], share));
        let normal = self.normals[from].lerp(self.normals[to], share);
        self.normals.push(normal.normalize_or(self.normals[from]));
        if !self.tangents.is_empty() {
            let [from, to] = [from, to].map(|corner| self.tangents[corner]);
            let tangent = from.truncate().lerp(to.truncate(), share);
            let tangent = tangent.normalize_or(from.truncate());
            self.tangents.push(tangent.extend(from.w));
        }
        self.uvs.push(self.uvs[from].lerp(self.uvs[to], share));
        if !self.colors.is_empty() {
            self.colors
                .push(self.colors[from].lerp(self.colors[to], share));
        }
        self.positions.len() as u32 - 1
    }

    /// Returns a mesh with only these corners, all of which have to be there.
    pub(crate) fn part(&self, indices: impl IntoIterator<Item = u32>) -> Mesh {
        let mut numbers = vec![u32::MAX; self.positions.len()];
        let mut part = Mesh::default();
        for index in indices {
            let number = &mut numbers[index as usize];
            if *number == u32::MAX {
                *number = part.corners.push(self, index as usize);
            }
            part.indices.push(*number);
        }
        part
    }
}

/// Is a list of triangles with one material.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    corners: Corners,
    /// Has three corners for each triangle, all of which are there.
    indices: Vec<u32>,
}

impl Mesh {
    /// Creates a mesh.
    ///
    /// # Panics
    ///
    /// Panics when its lists do not fit together.
    #[must_use]
    pub fn new(corners: Corners, indices: Vec<u32>) -> Self {
        let count = corners.positions.len();
        assert_eq!([corners.normals.len(), corners.uvs.len()], [count; 2]);
        assert!([0, count].contains(&corners.tangents.len()));
        assert!([0, count].contains(&corners.colors.len()));
        assert!(indices.len().is_multiple_of(3));
        assert!(indices.iter().all(|index| (*index as usize) < count));
        Mesh { corners, indices }
    }

    /// Returns all corners.
    #[must_use]
    pub fn corners(&self) -> &Corners {
        &self.corners
    }

    /// Returns the corners of each triangle, which are counterclockwise from outside.
    #[must_use]
    pub fn triangles(&self) -> &[[u32; 3]] {
        self.indices.as_chunks().0
    }

    /// Returns all corners, and three numbers of them for each triangle.
    #[must_use]
    pub fn into_parts(self) -> (Corners, Vec<u32>) {
        (self.corners, self.indices)
    }

    /// Returns a mesh with about this share of the triangles, if it can have far fewer.
    ///
    /// No corner is off by more than `error` while all of them are at `places`, as a share of the size.
    /// Corners stay as they are, so bones and morphs still move them.
    pub(crate) fn simpler(&self, places: &[Vec3], share: f32, error: f32) -> Option<Mesh> {
        self.simplified(places, share, error, SimplifyOptions::None)
    }

    /// Returns a mesh with as few triangles as possible whose places are off by this many inches at most.
    pub(crate) fn simpler_within(&self, inches: f32) -> Option<Mesh> {
        let places = &self.corners.positions;
        self.simplified(places, 0.0, inches, SimplifyOptions::ErrorAbsolute)
    }

    fn simplified(
        &self,
        places: &[Vec3],
        share: f32,
        error: f32,
        options: SimplifyOptions,
    ) -> Option<Mesh> {
        let places: Vec<[f32; 3]> = places.iter().map(Vec3::to_array).collect();
        let count = (self.len() as f32 * share) as usize * 3;
        let indices =
            meshopt::simplify_decoder(&self.indices, &places, count, error, options, None);
        let is_worth = (indices.len() as f32) < self.indices.len() as f32 * WORTH;
        (is_worth && !indices.is_empty()).then(|| self.corners.part(indices))
    }

    /// Returns how many triangles there are.
    #[must_use]
    pub fn len(&self) -> usize {
        self.indices.len() / 3
    }

    /// Returns whether there is nothing to draw.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }

    /// Returns the places of the corners of a triangle.
    pub(crate) fn places(&self, triangle: &[u32; 3]) -> [Vec3; 3] {
        triangle.map(|corner| self.corners.positions[corner as usize])
    }

    /// Adds everything from another mesh.
    pub(crate) fn append(&mut self, other: &Mesh) {
        let first = self.corners.positions.len() as u32;
        self.corners.positions.extend(&other.corners.positions);
        self.corners.normals.extend(&other.corners.normals);
        self.corners.tangents.extend(&other.corners.tangents);
        self.corners.uvs.extend(&other.corners.uvs);
        self.corners.colors.extend(&other.corners.colors);
        self.indices
            .extend(other.indices.iter().map(|index| first + index));
    }

    /// Adds a copy of a corner that faces another way, and returns its number.
    pub(crate) fn push_facing(&mut self, corner: u32, normal: Vec3) -> u32 {
        let mut copy = Corners::default();
        copy.push(&self.corners, corner as usize);
        copy.normals[0] = normal;
        self.corners.push(&copy, 0)
    }

    /// Adds the average of other corners, and returns its number.
    pub(crate) fn push_average(&mut self, others: &Corners, normal: Vec3) -> u32 {
        let share = 1.0 / others.positions.len() as f32;
        let corners = &mut self.corners;
        corners
            .positions
            .push(others.positions.iter().sum::<Vec3>() * share);
        corners.normals.push(normal);
        // An average can be nothing, so the first one has to do.
        corners.tangents.extend(others.tangents.first());
        corners.uvs.push(others.uvs.iter().sum::<Vec2>() * share);
        if !corners.colors.is_empty() {
            corners
                .colors
                .push(others.colors.iter().sum::<Vec4>() * share);
        }
        corners.positions.len() as u32 - 1
    }

    /// Adds a triangle between corners that are there.
    pub(crate) fn push_triangle(&mut self, triangle: [u32; 3]) {
        let count = self.corners.positions.len();
        debug_assert!(triangle.iter().all(|corner| (*corner as usize) < count));
        self.indices.extend(triangle);
    }

    /// Returns this mesh at another place.
    pub(crate) fn turned(&self, place: Affine3A) -> Mesh {
        let mut mesh = self.clone();
        let normals = place.matrix3.inverse().transpose();
        for at in &mut mesh.corners.positions {
            *at = place.transform_point3(*at);
        }
        for normal in &mut mesh.corners.normals {
            *normal = (normals * *normal).normalize_or(Vec3::Z);
        }
        let side = place.matrix3.determinant().signum();
        for tangent in &mut mesh.corners.tangents {
            let turned = place.transform_vector3(tangent.truncate());
            *tangent = turned.normalize_or(Vec3::X).extend(tangent.w * side);
        }
        if side < 0.0 {
            for corners in mesh.indices.as_chunks_mut::<3>().0 {
                corners.swap(1, 2);
            }
        }
        mesh
    }

    /// Moves everything.
    pub(crate) fn shift(&mut self, by: Vec3) {
        for place in &mut self.corners.positions {
            *place += by;
        }
    }

    /// Lets the texture repeat this often where it was there once.
    pub(crate) fn repeat_texture(&mut self, times: Vec2) {
        for uv in &mut self.corners.uvs {
            *uv *= times;
        }
    }

    /// Removes the directions of the texture from all corners.
    pub(crate) fn remove_tangents(&mut self) {
        self.corners.tangents.clear();
    }

    /// Removes the colors of all corners.
    pub(crate) fn remove_colors(&mut self) {
        self.corners.colors.clear();
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::f32::consts::TAU;

    use super::*;

    /// Returns a round wall without a bottom or a top.
    pub(crate) fn tube(sides: u32, height: f32, radius: f32) -> Mesh {
        let mut corners = Corners::default();
        for i in 0..=sides {
            let share = i as f32 / sides as f32;
            // The last corners are where the first ones are, at the other end of the texture.
            let out = Vec2::from_angle(TAU * (share % 1.0));
            for z in [0.0, 1.0] {
                corners.positions.push((out * radius).extend(z * height));
                corners.normals.push(out.extend(0.0));
                corners.uvs.push(Vec2::new(share, z));
            }
        }
        let triangles = (0..sides).flat_map(|i| {
            let [a, b, c, d] = [0, 1, 2, 3].map(|corner| 2 * i + corner);
            [a, c, d, a, d, b]
        });
        Mesh::new(corners, triangles.collect())
    }

    #[test]
    fn a_mirror_turns_the_texture_around() {
        let mut mesh = tube(4, 1.0, 1.0);
        let count = mesh.corners.positions.len();
        mesh.corners.tangents = vec![Vec4::new(0.0, 1.0, 0.0, 1.0); count];
        let mirrored = mesh.turned(Affine3A::from_scale(Vec3::new(1.0, -2.0, 1.0)));
        let expected = Vec4::new(0.0, -1.0, 0.0, -1.0);
        assert_eq!(mirrored.corners.tangents, vec![expected; count]);
        mesh.corners.push_between([0, 1], 0.5);
        assert_eq!(
            mesh.corners.tangents.last(),
            Some(&Vec4::new(0.0, 1.0, 0.0, 1.0))
        );
    }

    /// Returns the sum of the sizes of all triangles.
    pub(crate) fn area_of(mesh: &Mesh) -> f32 {
        let areas = mesh.triangles().iter().map(|triangle| {
            let [a, b, c] = mesh.places(triangle);
            (b - a).cross(c - a).length() / 2.0
        });
        areas.sum()
    }
}
