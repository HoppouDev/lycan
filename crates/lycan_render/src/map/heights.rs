//! Finds how high the map is everywhere, so that rain ends on it.

use bevy::asset::RenderAssetUsages;
use bevy::image::ToExtents;
use bevy::math::Affine3A;
use bevy::prelude::*;
use bevy::render::render_resource::{TextureDimension, TextureFormat};
use lycan_map::{Kind, Map, Mesh};

/// Is how many heights there are on each side.
const CELLS: usize = 1024;
/// Is the height of places that have nothing.
const NOWHERE: f32 = -1e9;
/// Is how many inches it rains beyond where one can walk.
const MARGIN: f32 = 2700.0;

/// Has the highest place in each cell of a square, in inches with z up.
#[derive(Clone, Debug)]
pub(super) struct Heights {
    /// Is where one can walk.
    pub(super) low: Vec3,
    pub(super) high: Vec3,
    pub(super) middle: Vec2,
    pub(super) side: f32,
    cells: Vec<Cell>,
}

/// Is the highest place in a cell.
#[derive(Clone, Copy, Debug)]
struct Cell {
    height: f32,
    is_water: bool,
}

impl Heights {
    /// Creates heights for an area without anything on it.
    pub(super) fn new(low: Vec3, high: Vec3) -> Self {
        let size = (high - low).xy();
        let empty = Cell {
            height: NOWHERE,
            is_water: false,
        };
        Heights {
            low,
            high,
            middle: (low + high).xy() / 2.0,
            side: size.max_element().max(0.0) + 2.0 * MARGIN,
            cells: vec![empty; CELLS * CELLS],
        }
    }

    /// Measures everything on a map that holds back rain, which leaves don't.
    pub(super) fn of(map: &Map) -> Self {
        let mut heights = Heights::new(map.area.low, map.area.high);
        for copy in map.placements.iter().filter(|copy| !copy.is_outside) {
            let shape = &map.shapes[copy.shape];
            let material = &map.materials[shape.material];
            let has_holes = matches!(material.kind, Kind::Plant(_) | Kind::Fuzz(_) | Kind::Fur(_));
            if has_holes || material.cutout.is_some() {
                continue;
            }
            // The simplest form is good enough for drops.
            let mesh = shape.far.last().map_or(&shape.mesh, |far| &far.mesh);
            let place =
                Affine3A::from_scale_rotation_translation(copy.scale, copy.turn, copy.place);
            heights.add(mesh, place, matches!(material.kind, Kind::Water(_)));
        }
        for tile in map.ground.iter().flat_map(|ground| ground.tiles()) {
            heights.add(tile, Affine3A::IDENTITY, false);
        }
        heights
    }

    /// Adds a mesh at a place.
    fn add(&mut self, mesh: &Mesh, place: Affine3A, is_water: bool) {
        let corners = &mesh.corners().positions;
        let corners: Vec<_> = corners
            .iter()
            .map(|corner| self.on_grid(place.transform_point3(*corner)))
            .collect();
        for triangle in mesh.triangles() {
            self.fill(triangle.map(|corner| corners[corner as usize]), is_water);
        }
    }

    /// Returns a place in cells, with its height in inches.
    fn on_grid(&self, place: Vec3) -> Vec3 {
        let cells = CELLS as f32;
        ((place.xy() - self.middle) / self.side * cells + cells / 2.0).extend(place.z)
    }

    /// Adds a triangle whose corners are in cells.
    pub(super) fn fill(&mut self, corners: [Vec3; 3], is_water: bool) {
        // Small triangles may miss the middle of each cell.
        for corner in corners {
            self.raise(corner.floor().as_ivec3().xy(), corner.z, is_water);
        }
        let [a, b, c] = corners.map(Vec3::xy);
        let turn = (b - a).perp_dot(c - a);
        if turn == 0.0 || !turn.is_finite() {
            return;
        }
        let most = Vec2::splat(CELLS as f32 - 1.0);
        let first = (a.min(b).min(c) - 0.5).ceil().max(Vec2::ZERO);
        let last = (a.max(b).max(c) - 0.5).floor().min(most);
        for y in first.y as i32..=last.y as i32 {
            for x in first.x as i32..=last.x as i32 {
                let middle = vec2(x as f32, y as f32) + 0.5;
                // Each corner counts by the size of the triangle across from it.
                let shares = vec3(
                    (c - b).perp_dot(middle - b),
                    (a - c).perp_dot(middle - c),
                    (b - a).perp_dot(middle - a),
                ) / turn;
                if shares.min_element() >= 0.0 {
                    let height = shares.dot(Vec3::from(corners.map(|corner| corner.z)));
                    self.raise(ivec2(x, y), height, is_water);
                }
            }
        }
    }

    /// Notes something in a cell, unless something else is above it.
    fn raise(&mut self, at: IVec2, height: f32, is_water: bool) {
        let cells = 0..CELLS as i32;
        if cells.contains(&at.x) && cells.contains(&at.y) {
            let cell = &mut self.cells[at.y as usize * CELLS + at.x as usize];
            if height > cell.height {
                *cell = Cell { height, is_water };
            }
        }
    }

    /// Returns the height of the water at a place, if nothing else is above it.
    pub(super) fn water(&self, place: Vec2) -> Option<f32> {
        let at = self.on_grid(place.extend(0.0)).xy().floor().as_ivec2();
        let cells = 0..CELLS as i32;
        let is_there = cells.contains(&at.x) && cells.contains(&at.y);
        let cell = is_there.then(|| self.cells[at.y as usize * CELLS + at.x as usize])?;
        cell.is_water.then_some(cell.height)
    }

    /// Returns a picture whose first number is the height, and whose second one is 1 for water.
    pub(super) fn picture(&self) -> Image {
        let numbers = self
            .cells
            .iter()
            .flat_map(|cell| [cell.height, f32::from(u8::from(cell.is_water))]);
        Image::new(
            UVec2::splat(CELLS as u32).to_extents(),
            TextureDimension::D2,
            numbers.flat_map(f32::to_le_bytes).collect(),
            TextureFormat::Rg32Float,
            RenderAssetUsages::RENDER_WORLD,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(heights: &Heights, x: usize, y: usize) -> (f32, bool) {
        let cell = heights.cells[y * CELLS + x];
        (cell.height, cell.is_water)
    }

    #[test]
    fn rain_ends_on_the_highest_thing() {
        let mut heights = Heights::new(Vec3::ZERO, Vec3::splat(1000.0));
        let slope = [
            vec3(0.0, 0.0, 0.0),
            vec3(100.0, 0.0, 100.0),
            vec3(0.0, 100.0, 0.0),
        ];
        heights.fill(slope, false);
        heights.fill(
            [[0.0, 0.0], [40.0, 0.0], [0.0, 40.0]].map(|[x, y]| vec3(x, y, 20.0)),
            true,
        );
        // The slope is lower than the water at first, and higher later.
        assert_eq!(at(&heights, 5, 5), (20.0, true));
        assert_eq!(at(&heights, 30, 5), (30.5, false));
        assert_eq!(at(&heights, 90, 90), (NOWHERE, false));
    }

    #[test]
    fn water_is_only_found_where_nothing_covers_it() {
        let mut heights = Heights::new(Vec3::ZERO, Vec3::splat(1000.0));
        let square = |height: f32, end: f32| {
            let corners = [vec2(400.0, 400.0), vec2(end, 400.0), vec2(400.0, end)];
            corners.map(|corner| heights.on_grid(corner.extend(height)))
        };
        let (water, bridge) = (square(20.0, 700.0), square(50.0, 450.0));
        heights.fill(water, true);
        heights.fill(bridge, false);
        assert_eq!(heights.water(vec2(500.0, 500.0)), Some(20.0));
        assert_eq!(heights.water(vec2(410.0, 410.0)), None);
        assert_eq!(heights.water(vec2(900.0, 900.0)), None);
        assert_eq!(heights.water(Vec2::splat(1e9)), None);
    }

    #[test]
    fn things_beside_the_map_and_broken_ones_are_left_out() {
        let mut heights = Heights::new(Vec3::ZERO, Vec3::ONE);
        heights.fill(
            [Vec3::splat(-50.0), Vec3::splat(f32::NAN), Vec3::splat(1e9)],
            false,
        );
        heights.fill(
            [
                vec3(-9.0, -9.0, 1.0),
                vec3(1e7, -9.0, 1.0),
                vec3(-9.0, 1e7, 1.0),
            ],
            false,
        );
        let (height, is_water) = at(&heights, CELLS - 1, CELLS - 1);
        assert!((height - 1.0).abs() < 1e-3 && !is_water, "{height}");
    }
}
