//! Turns chosen stays into smooth voxels, in the layout of the textures on the graphics card.

use glam::{IVec3, UVec3, Vec2, Vec3};
use half::f16;
use half::slice::HalfFloatSliceExt;
use lycan_recording::{MapId, Recording};
use rayon::prelude::*;

use crate::area::Area;
use crate::grid::Grid;
use crate::jumps::pack;
use crate::smooth::{BORDERED, Smoother, Weights, step};
use crate::stays::{Choice, Stays};
use crate::tree::{CUBE, NEIGHBORS, SIDE, Tree, neighbors, place};

/// Is how many voxels apart [`Voxels::hit`] looks, which misses nothing that is as wide as one.
const HIT_STEP: f32 = 0.7;

/// Is the least time that voxels can tell apart, in seconds for a cubic meter.
const LEAST: f32 = 1.0 / 128.0;
/// Is how often that can double, which reaches 24 days.
const DOUBLINGS: f32 = 28.0;
/// Has both of them for the shader.
pub const SCALE: Vec2 = Vec2::new(LEAST, DOUBLINGS);

/// Is the share of bricks that all get the first color, because some are barely touched.
const COLD: f32 = 0.05;
/// Is the share of bricks that all get the last color.
///
/// Single ones would take most of the scale for themselves otherwise.
const HOT: f32 = 0.001;

/// Is how many values tell the color in a brick, which has one at each corner.
pub const CORNERS: usize = 2;

/// Returns how much time a place has on a logarithmic scale from 0 to 1.
///
/// `density` is in seconds for a cubic meter. Someone who stands still would outshine all ways on
/// a plain scale.
#[must_use]
pub fn level(density: f32) -> f32 {
    ((density / LEAST).log2() / DOUBLINGS).clamp(0.0, 1.0)
}

/// Returns the seconds for a cubic meter that a level stands for.
#[must_use]
pub fn density(level: f32) -> f32 {
    LEAST * (level * DOUBLINGS).exp2()
}

/// Has the voxels of a recording at one level of detail.
#[derive(Debug)]
pub struct Voxels {
    /// Says where voxels are.
    grid: Grid,
    /// Has the bricks with voxels.
    tree: Tree,
    stays: Stays,
    /// Has the seconds in each voxel of the bricks that someone was in, in the order of the stays.
    seconds: Vec<[f32; CUBE]>,
    /// Is where in there each brick is, or missing where nobody was.
    ///
    /// Time only spreads to more than half of all bricks.
    visited: Vec<Option<u32>>,
    /// Is how many bricks the textures have on each axis.
    bricks: UVec3,
    /// Has the level of each voxel, in bricks with a border.
    levels: Vec<f16>,
    /// Has the highest level in each brick with its border, from 0 to 255.
    highest: Vec<u8>,
    /// Tells the shader where bricks are.
    nodes: Vec<u32>,
    /// Has the level around the corners of each brick, which gives voxels a color.
    corners: Vec<f16>,
    /// Is the reach of the smoothing, or missing before the first build.
    reach: Option<usize>,
}

/// Tells what a build did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Build {
    /// Has the numbers of the bricks whose levels changed, in order.
    pub changed: Vec<usize>,
    /// Are the levels that get the first and the last color in 3D.
    pub voxels: [f32; 2],
    /// Are the same in 2D, for the time in a column in seconds for a square meter.
    pub columns: [f32; 2],
    /// Is how many voxels apart a ray through fog has to look.
    pub step: f32,
}

/// Is what a build knows about a brick.
#[derive(Clone, Copy, Debug, Default)]
struct Sum {
    seconds: f32,
    is_changed: bool,
}

impl Voxels {
    /// Finds all stays on a map, but does not count them yet.
    pub fn new(recording: &Recording, map: MapId, area: &Area, voxel: f32) -> Self {
        let grid = Grid::new(area, voxel);
        let (tree, stays) = Stays::find(recording, map, area, &grid);
        let count = tree.places.len();
        let mut visited = vec![None; count];
        for (index, brick) in (0..).zip(stays.bricks()) {
            visited[*brick] = Some(index);
        }
        let nodes = vec![0; tree.nodes.len()];
        // A cube of bricks fits every graphics card and wastes little.
        let side = (count as f32).cbrt().ceil().max(1.0) as u32;
        let layers = count.div_ceil((side * side) as usize).max(1) as u32;
        let bricks = UVec3::new(side, side, layers);
        let size = |side: usize| bricks.element_product() as usize * side.pow(3);
        Voxels {
            grid,
            tree,
            seconds: vec![[0.0; CUBE]; stays.bricks().len()],
            visited,
            stays,
            bricks,
            levels: vec![f16::ZERO; size(BORDERED)],
            highest: vec![0; size(1)],
            nodes,
            corners: vec![f16::ZERO; size(CORNERS)],
            reach: None,
        }
    }

    /// Returns where the voxels are.
    #[must_use]
    pub fn grid(&self) -> &Grid {
        &self.grid
    }

    /// Returns how many bricks the textures have on each axis.
    #[must_use]
    pub fn bricks(&self) -> UVec3 {
        self.bricks
    }

    /// Returns the level of each voxel, in bricks with a border.
    #[must_use]
    pub fn levels(&self) -> &[f16] {
        &self.levels
    }

    /// Returns the level around the corners of each brick, which gives voxels a color.
    #[must_use]
    pub fn corners(&self) -> &[f16] {
        &self.corners
    }

    /// Returns the numbers that tell the shader where bricks are, whose count never changes.
    #[must_use]
    pub fn nodes(&self) -> &[u32] {
        &self.nodes
    }

    /// Counts the chosen stays, and lets their time spread over `reach` voxels in each direction.
    pub fn build(&mut self, choice: &Choice, reach: usize) -> Build {
        let is_new = self.reach.replace(reach) != Some(reach);
        let stays = &self.stays;
        let counted: Vec<Sum> = self
            .seconds
            .par_iter_mut()
            .enumerate()
            .map_init(
                || [0.0; CUBE],
                |counted, (index, seconds)| {
                    stays.add_up(index, choice, counted);
                    let is_changed = counted != seconds;
                    if is_changed {
                        seconds.copy_from_slice(counted);
                    }
                    Sum {
                        seconds: counted.iter().sum(),
                        is_changed: is_changed || is_new,
                    }
                },
            )
            .collect();
        let nobody = Sum {
            seconds: 0.0,
            is_changed: is_new,
        };
        let mut sums = vec![nobody; self.visited.len()];
        for (brick, sum) in stays.bricks().iter().zip(counted) {
            sums[*brick] = sum;
        }
        let changed = self.smooth(&sums, &Weights::new(reach));
        self.nodes = pack(&self.tree, self.bricks, &self.highest);
        self.color(&sums);
        let side = self.grid.brick();
        let bricks = sums.iter().map(|sum| sum.seconds / side.powi(3));
        let columns = self.columns(&sums).into_iter();
        Build {
            changed,
            voxels: ends(bricks),
            columns: ends(columns.map(|seconds| seconds / side.powi(2))),
            step: step(reach),
        }
    }

    /// Smooths every brick that a change reaches, and returns their numbers.
    fn smooth(&mut self, sums: &[Sum], weights: &Weights) -> Vec<usize> {
        let (tree, visited, seconds) = (&self.tree, &self.visited, &self.seconds);
        let volume = self.grid.voxel.powi(3);
        let [width, height] = [self.bricks.x, self.bricks.y].map(|side| side as usize);
        let in_layer = width * height;
        self.levels
            .par_chunks_exact_mut(in_layer * BORDERED.pow(3))
            .zip(self.highest.par_chunks_exact_mut(in_layer))
            .enumerate()
            .map_init(Smoother::default, |smoother, (layer, (levels, highest))| {
                let mut changed = Vec::new();
                let numbers = layer * in_layer..sums.len().min((layer + 1) * in_layer);
                for number in numbers {
                    let mut around = [None; NEIGHBORS];
                    let mut is_reached = false;
                    for (brick, by) in around.iter_mut().zip(neighbors()) {
                        let Some(other) = tree.find(tree.places[number] + by) else {
                            continue;
                        };
                        is_reached |= sums[other].is_changed;
                        let index = visited[other].filter(|_| sums[other].seconds > 0.0);
                        *brick = index.map(|index| &seconds[index as usize]);
                    }
                    if !is_reached {
                        continue;
                    }
                    let mut smoothed = [0.0; BORDERED.pow(3)];
                    if around.iter().any(Option::is_some) {
                        smoother.smooth(&around, weights, &mut smoothed);
                    }
                    let at = place(number % in_layer, self.bricks);
                    let smoothed = smoothed.map(|seconds| level(seconds / volume));
                    // Rays skip bricks by this, so it must not be lower than what the texture has.
                    let most = f16::from_f32(smoothed.iter().copied().fold(0.0, f32::max));
                    highest[number % in_layer] = (most.to_f32() * 255.0).ceil() as u8;
                    // Most neighbors of a change are too far away from it to differ.
                    if store(&smoothed, at, width, height, levels) {
                        changed.push(number);
                    }
                }
                changed
            })
            .flatten()
            .collect()
    }

    /// Writes the level at the corners of each brick, as the average of the bricks that meet there.
    fn color(&mut self, sums: &[Sum]) {
        let tree = &self.tree;
        let volume = self.grid.brick().powi(3);
        let [width, height] = [self.bricks.x, self.bricks.y].map(|side| side as usize);
        let corners: Vec<[f32; CORNERS.pow(3)]> = (0..sums.len())
            .into_par_iter()
            .map(|number| {
                let near =
                    neighbors().map(|by| Some(sums[tree.find(tree.places[number] + by)?].seconds));
                let near: Vec<Option<f32>> = near.collect();
                std::array::from_fn(|corner| {
                    let at = [corner & 1, corner >> 1 & 1, corner >> 2];
                    let meeting = (0..8).filter_map(|by| {
                        let at = [at[0] + (by & 1), at[1] + (by >> 1 & 1), at[2] + (by >> 2)];
                        near[at[0] + 3 * (at[1] + 3 * at[2])].filter(|seconds| *seconds > 0.0)
                    });
                    let (sum, count) = meeting.fold((0.0, 0.0), |(sum, count), seconds| {
                        (sum + seconds, count + 1.0)
                    });
                    level(sum / (volume * f32::max(count, 1.0)))
                })
            })
            .collect();
        let (row, plane) = (width * CORNERS, width * height * CORNERS.pow(2));
        for (number, corners) in corners.iter().enumerate() {
            let at = place(number, self.bricks).as_uvec3() * CORNERS as u32;
            let start = at.x as usize + row * at.y as usize + plane * at.z as usize;
            for (corner, level) in corners.iter().enumerate() {
                let by = (corner & 1) + row * (corner >> 1 & 1) + plane * (corner >> 2);
                self.corners[start + by] = f16::from_f32(*level);
            }
        }
    }

    /// Returns how many seconds each column of bricks has.
    fn columns(&self, sums: &[Sum]) -> Vec<f32> {
        let size = self.tree.blocks * SIDE as u32;
        let mut columns = vec![0.0; (size.x * size.z) as usize];
        for (place, sum) in self.tree.places.iter().zip(sums) {
            columns[place.x as usize + size.x as usize * place.z as usize] += sum.seconds;
        }
        columns
    }

    /// Returns how far away a ray first meets a level, in meters.
    #[must_use]
    pub fn hit(&self, origin: Vec3, direction: Vec3, level: f32) -> Option<f32> {
        let walls = [self.grid.low, self.grid.low + self.grid.size()]
            .map(|wall| (wall - origin) / direction);
        let start = walls[0].min(walls[1]).max_element().max(0.0);
        let end = walls[0].max(walls[1]).min_element();
        let step = self.grid.voxel * HIT_STEP;
        let steps =
            (0..((end - start) / step).max(0.0) as u32).map(|index| start + index as f32 * step);
        steps
            .into_iter()
            .find(|distance| self.level(origin + direction * *distance) >= level)
    }

    /// Returns the level around a place in meters.
    #[must_use]
    pub fn level(&self, place: Vec3) -> f32 {
        let voxel = self.grid.voxel(place);
        let Some(number) = self.tree.find(voxel >> SIDE.ilog2()) else {
            return 0.0;
        };
        let voxel = (voxel & (SIDE as i32 - 1)) + 1;
        let at = self::place(number, self.bricks) * BORDERED as i32 + voxel;
        let size = self.bricks.as_ivec3() * BORDERED as i32;
        self.levels[(at.x + size.x * (at.y + size.y * at.z)) as usize].to_f32()
    }
}

/// Returns the levels that get the first and the last color, for the time in each place.
fn ends(densities: impl Iterator<Item = f32>) -> [f32; 2] {
    let visited = densities.filter(|density| *density > 0.0);
    let mut levels: Vec<f32> = visited.map(level).collect();
    if levels.is_empty() {
        return [0.0, 1.0];
    }
    let last = (levels.len() - 1) as f32;
    // With few places, the very last one gets the last color.
    [last * COLD, (last * (1.0 - HOT)).ceil()].map(|index| {
        let (_, level, _) = levels.select_nth_unstable_by(index as usize, f32::total_cmp);
        *level
    })
}

/// Writes a brick with its border to its place in a layer of the texture.
///
/// Returns whether anything there changed.
fn store(
    brick: &[f32; BORDERED.pow(3)],
    at: IVec3,
    width: usize,
    height: usize,
    levels: &mut [f16],
) -> bool {
    let mut converted = [f16::ZERO; BORDERED.pow(3)];
    converted.convert_from_f32_slice(brick);
    let (row, plane) = (width * BORDERED, width * height * BORDERED.pow(2));
    let mut is_changed = false;
    let start = at.x as usize * BORDERED + row * (at.y as usize * BORDERED);
    for (index, values) in converted.as_chunks::<BORDERED>().0.iter().enumerate() {
        let start = start + row * (index % BORDERED) + plane * (index / BORDERED);
        let levels = &mut levels[start..start + BORDERED];
        is_changed |= levels != values;
        levels.copy_from_slice(values);
    }
    is_changed
}

#[cfg(test)]
mod tests {
    use glam::vec3;

    use lycan_recording::Moment;
    use lycan_recording::samples::recording;

    use super::*;

    /// Returns someone who stands still for 10 seconds, and someone else who runs past.
    fn build_all() -> (Recording, Voxels) {
        let players: Vec<_> = (0..=200)
            .map(|i| {
                [
                    (0, vec3(0.3, 0.3, 0.3)),
                    (1, vec3(i as f32 * 0.4, 0.3, 6.3)),
                ]
            })
            .collect();
        let captures = (0..)
            .zip(&players)
            .map(|(i, players)| (i * 50, 0, &players[..]));
        let recording = recording(&captures.collect::<Vec<_>>());
        let area = Area::find(&recording, MapId::default()).unwrap();
        let voxels = Voxels::new(&recording, MapId::default(), &area, 0.125);
        (recording, voxels)
    }

    fn everything() -> Choice {
        Choice {
            time: Moment::BEGIN..Moment::MAX,
            players: None,
        }
    }

    #[test]
    fn more_time_gives_a_higher_level_and_nobody_none() {
        let (_, mut voxels) = build_all();
        voxels.build(&everything(), 3);
        let [still, run, side, far] = [
            vec3(0.3, 0.3, 0.3),
            vec3(40.0, 0.3, 6.3),
            vec3(40.0, 0.3, 6.6),
            vec3(40.0, 0.3, 8.3),
        ]
        .map(|place| voxels.level(place));
        assert!(
            still > run && run > side && side > far,
            "{still} {run} {side} {far}"
        );
        assert_eq!(far, 0.0);
        // A run without gaps has the same level everywhere.
        for x in 10..70 {
            let level = voxels.level(vec3(x as f32, 0.3, 6.3));
            assert!((level - run).abs() < 0.02, "{level} is not {run} at {x}");
        }
    }

    #[test]
    fn an_update_equals_a_fresh_build_and_only_touches_changes() {
        let (recording, mut voxels) = build_all();
        let part = Choice {
            time: Moment::BEGIN..Moment::from_millis(5000),
            players: None,
        };
        voxels.build(&part, 3);
        let updated = voxels.build(&everything(), 3);
        assert_eq!(voxels.build(&everything(), 3).changed, [0; 0]);

        let area = Area::find(&recording, MapId::default()).unwrap();
        let mut fresh = Voxels::new(&recording, MapId::default(), &area, 0.125);
        let build = fresh.build(&everything(), 3);
        assert_eq!(updated.voxels, build.voxels);
        assert_eq!(updated.columns, build.columns);
        assert!(fresh.levels == voxels.levels && fresh.corners == voxels.corners);
        // A different reach changes bricks even though the time is the same.
        assert!(!voxels.build(&everything(), 1).changed.is_empty());
    }

    #[test]
    fn only_bricks_with_people_in_them_keep_their_time() {
        let (_, mut voxels) = build_all();
        voxels.build(&everything(), 3);
        let brick = |place| voxels.tree.find(voxels.grid.voxel(place) >> SIDE.ilog2());
        let there = brick(vec3(0.3, 0.3, 0.3)).unwrap();
        let beside = brick(vec3(-0.3, 0.3, 0.3)).unwrap();
        assert!(voxels.visited[there].is_some() && voxels.visited[beside].is_none());
        // Time spreads there nevertheless.
        assert!(voxels.highest[beside] > 0);
        assert!(voxels.seconds.len() < voxels.tree.places.len() / 2);
    }

    #[test]
    fn colors_span_from_the_least_to_the_most_time() {
        let (_, mut voxels) = build_all();
        let build = voxels.build(&everything(), 3);
        let [cold, hot] = build.voxels;
        assert!(0.0 < cold && cold < hot && hot < 1.0, "{build:?}");
        let highest = voxels.corners.iter().copied().fold(f16::ZERO, f16::max);
        assert!(highest.to_f32() >= hot - 0.01);
        let nobody = Choice {
            time: Moment::BEGIN..Moment::BEGIN,
            players: None,
        };
        let build = voxels.build(&nobody, 3);
        assert_eq!(build.voxels, [0.0, 1.0]);
        assert!(voxels.levels.iter().all(|level| *level == f16::ZERO));
    }

    #[test]
    fn a_level_stands_for_a_density() {
        for value in [0.1, 1.0, 60.0, 36_000.0] {
            assert!((density(level(value)) / value - 1.0).abs() < 1e-3);
        }
        assert_eq!((level(0.0), level(f32::MAX)), (0.0, 1.0));
    }
}
