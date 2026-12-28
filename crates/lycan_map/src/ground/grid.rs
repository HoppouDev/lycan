//! Turns heights into meshes with fewer triangles.

use std::ops::Range;

use glam::{Affine3A, Vec2, Vec3};
use meshopt::SimplifyOptions;
use rayon::prelude::*;

use crate::mesh::{Corners, Mesh};

/// Is how many cells a tile has on each side, so that hidden parts of the ground can be left out.
const TILE: usize = 32;
/// Is how far the ground may be off in inches, which are about 5 cm.
const ERROR: f32 = 2.0;
/// Marks a sample without any ground.
const HOLE: u32 = 1 << 18;

/// Has a height for each sample.
pub(super) struct Grid<'a> {
    /// Is how many samples there are on each side.
    pub(super) side: usize,
    /// Is how long each side is.
    pub(super) size: f32,
    pub(super) heights: Vec<f32>,
    pub(super) cover: &'a [u32],
    /// Is where the corner of the ground is.
    pub(super) place: Affine3A,
}

impl Grid<'_> {
    /// Returns all parts of the ground, except for holes.
    pub(super) fn tiles(&self) -> Vec<Mesh> {
        let last = self.side - 1;
        let starts: Vec<[usize; 2]> = (0..last)
            .step_by(TILE)
            .flat_map(|y| (0..last).step_by(TILE).map(move |x| [x, y]))
            .collect();
        let tiles = starts.par_iter().map(|start| {
            let [xs, ys] = start.map(|start| start..(start + TILE).min(last) + 1);
            self.tile(&xs, &ys)
        });
        tiles.filter(|tile| !tile.is_empty()).collect()
    }

    fn height(&self, x: usize, y: usize) -> f32 {
        self.heights[x.min(self.side - 1) + y.min(self.side - 1) * self.side]
    }

    /// Returns the ground between these samples.
    fn tile(&self, xs: &Range<usize>, ys: &Range<usize>) -> Mesh {
        let mut corners = Corners::default();
        for y in ys.clone() {
            for x in xs.clone() {
                // A sample is the middle of a cell.
                let uv = (Vec2::new(x as f32, y as f32) + 0.5) / self.side as f32;
                corners.positions.push(self.position(x, y));
                corners.normals.push(self.normal(x, y));
                corners.uvs.push(uv);
            }
        }
        let places: Vec<[f32; 3]> = corners.positions.iter().map(Vec3::to_array).collect();
        // Borders stay as they are, so that no gaps open between tiles.
        let options = SimplifyOptions::LockBorder | SimplifyOptions::ErrorAbsolute;
        let indices = self.triangles(xs, ys);
        corners.part(meshopt::simplify_decoder(
            &indices, &places, 0, ERROR, options, None,
        ))
    }

    /// Returns how long the side of a cell is.
    fn cell(&self) -> f32 {
        self.size / self.side as f32
    }

    fn position(&self, x: usize, y: usize) -> Vec3 {
        let place = (Vec2::new(x as f32, y as f32) + 0.5) * self.cell();
        self.place.transform_point3(place.extend(self.height(x, y)))
    }

    fn normal(&self, x: usize, y: usize) -> Vec3 {
        let cell = self.cell();
        let slope = |low: f32, high: f32| (low - high) / (2.0 * cell);
        let normal = Vec3::new(
            slope(self.height(x.saturating_sub(1), y), self.height(x + 1, y)),
            slope(self.height(x, y.saturating_sub(1)), self.height(x, y + 1)),
            1.0,
        );
        self.place.transform_vector3(normal).normalize_or(Vec3::Z)
    }

    /// Returns two triangles for each cell between these samples that has no hole.
    fn triangles(&self, xs: &Range<usize>, ys: &Range<usize>) -> Vec<u32> {
        let width = xs.len() as u32;
        let mut indices = Vec::new();
        for y in 0..ys.len() - 1 {
            for x in 0..xs.len() - 1 {
                let corners = [[x, y], [x + 1, y], [x, y + 1], [x + 1, y + 1]];
                let is_hole = |[x, y]: &[usize; 2]| {
                    self.cover[xs.start + x + (ys.start + y) * self.side] & HOLE != 0
                };
                if corners.iter().any(is_hole) {
                    continue;
                }
                let [a, b, c, d] = corners.map(|[x, y]| x as u32 + y as u32 * width);
                indices.extend([a, b, d, a, d, c]);
            }
        }
        indices
    }
}
