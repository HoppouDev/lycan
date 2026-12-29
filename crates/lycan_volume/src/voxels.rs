//! Turns chosen stays into smooth voxels, in the layout of the textures on the graphics card.

use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};

use glam::{IVec3, UVec3, Vec2, Vec3};
use half::f16;
use half::slice::HalfFloatSliceExt;
use lycan_recording::{MapId, Recording};
use rayon::prelude::*;

use crate::area::Area;
use crate::grid::Grid;
use crate::jumps::Jumps;
use crate::smooth::{BORDERED, Smoother, Weights, step};
use crate::stays::{Choice, Stays};
use crate::tree::{CUBE, NEIGHBORS, SIDE, Tree, place};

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
    ///
    /// Bricks that were added since the last build are still missing.
    seconds: Vec<[f32; CUBE]>,
    /// Says which stays in each of these bricks were counted.
    counted: Vec<Range<usize>>,
    /// Has the seconds in each whole brick.
    sums: Vec<f32>,
    /// Is how many bricks the textures have on each axis.
    bricks: UVec3,
    /// Has the level of each voxel, in bricks with a border.
    levels: Vec<f16>,
    /// Has the highest level in each brick with its border, from 0 to 255.
    highest: Vec<u8>,
    /// Tells the shader where bricks are.
    jumps: Jumps,
    /// Has the level around the corners of each brick, which gives voxels a color.
    corners: Vec<f16>,
    /// Has the people and the reach of the last build, or nothing before the first one.
    last: Option<(Option<Vec<bool>>, usize)>,
}

/// Tells what a build did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Build {
    /// Has the numbers of the bricks whose levels or colors changed, in order.
    pub changed: Vec<usize>,
    /// Says which nodes changed.
    pub nodes: Vec<Range<usize>>,
    /// Are the levels that get the first and the last color in 3D.
    pub voxels: [f32; 2],
    /// Are the same in 2D, for the time in a column in seconds for a square meter.
    pub columns: [f32; 2],
    /// Is how many voxels apart a ray through fog has to look.
    pub step: f32,
}

impl Voxels {
    /// Finds all stays on a map, but does not count them yet.
    pub fn new(recording: &Recording, map: MapId, area: &Area, voxel: f32) -> Self {
        let grid = Grid::new(area, voxel);
        let (tree, stays) = Stays::find(recording, map, area, &grid);
        let count = tree.places.len();
        // A cube of bricks fits every graphics card and wastes little.
        let side = (count as f32).cbrt().ceil().max(1.0) as u32;
        let layers = count.div_ceil((side * side) as usize).max(1) as u32;
        let bricks = UVec3::new(side, side, layers);
        let size = |side: usize| bricks.element_product() as usize * side.pow(3);
        Voxels {
            grid,
            jumps: Jumps::new(&tree),
            tree,
            counted: Vec::new(),
            sums: vec![0.0; count],
            seconds: Vec::new(),
            stays,
            bricks,
            levels: vec![f16::ZERO; size(BORDERED)],
            highest: vec![0; size(1)],
            corners: vec![f16::ZERO; size(CORNERS)],
            last: None,
        }
    }

    /// Adds what happened in some captures of the map, which have to come after all others.
    ///
    /// `area` has to be the same as before, and nothing outside of it counts.
    pub fn grow(&mut self, recording: &Recording, map: MapId, area: &Area, captures: Range<usize>) {
        (self.stays).grow(recording, map, captures, area, &self.grid, &self.tree);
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
        self.jumps.nodes()
    }

    /// Counts the chosen stays, and lets their time spread over `reach` voxels in each direction.
    ///
    /// This only calculates again what differs from the last build.
    pub fn build(&mut self, choice: &Choice, reach: usize) -> Build {
        let last = self.last.replace((choice.players.clone(), reach));
        let is_same = last.as_ref().is_some_and(|last| last.0 == choice.players);
        let counted = self.count(choice, is_same);
        let is_reached = match last {
            Some((_, last)) if last == reach => self.reached(&counted),
            _ => vec![true; self.sums.len()],
        };
        let changed = self.smooth(&is_reached, &Weights::new(reach));
        let highest = &self.highest;
        let nodes = (self.jumps).update(&self.tree, self.bricks, highest, &changed);
        let side = self.grid.brick();
        let bricks = self.sums.iter().map(|seconds| seconds / side.powi(3));
        let columns = self.columns().into_iter();
        Build {
            changed,
            nodes,
            voxels: ends(bricks),
            columns: ends(columns.map(|seconds| seconds / side.powi(2))),
            step: step(reach),
        }
    }

    /// Adds up the chosen stays, and returns the numbers of the bricks that have another time now.
    ///
    /// `is_same` says whether the people are the same as last time.
    fn count(&mut self, choice: &Choice, is_same: bool) -> Vec<usize> {
        let (stays, players) = (&self.stays, choice.players.as_deref());
        self.seconds.resize(stays.len(), [0.0; CUBE]);
        self.counted.resize(stays.len(), 0..0);
        let sums: Vec<(usize, f32)> = self
            .seconds
            .par_iter_mut()
            .zip(&mut self.counted)
            .enumerate()
            .map_init(
                || [0.0; CUBE],
                |seconds, (index, (old, counted))| {
                    let chosen = stays.within(index, &choice.time, counted);
                    if is_same && *counted == chosen {
                        return None;
                    }
                    counted.clone_from(&chosen);
                    stays.add_up(index, chosen, players, seconds);
                    let is_changed = seconds != old;
                    old.copy_from_slice(seconds);
                    is_changed.then(|| (stays.brick(index), seconds.iter().sum()))
                },
            )
            .flatten_iter()
            .collect();
        for (brick, seconds) in &sums {
            self.sums[*brick] = *seconds;
        }
        sums.into_iter().map(|(brick, _)| brick).collect()
    }

    /// Returns for each brick whether time can spread there from any of these.
    fn reached(&self, from: &[usize]) -> Vec<bool> {
        let is_reached: Vec<_> = self.sums.iter().map(|_| AtomicBool::new(false)).collect();
        from.par_iter().for_each(|number| {
            for near in self.tree.around(*number).into_iter().flatten() {
                is_reached[near].store(true, Ordering::Relaxed);
            }
        });
        let is_reached = is_reached.into_iter();
        is_reached.map(AtomicBool::into_inner).collect()
    }

    /// Smooths and colors every brick that a change reaches, and returns those that differ now.
    fn smooth(&mut self, is_reached: &[bool], weights: &Weights) -> Vec<usize> {
        let (tree, stays, seconds) = (&self.tree, &self.stays, &self.seconds);
        let (sums, bricks) = (&self.sums, self.bricks);
        let [voxel, brick] = [self.grid.voxel, self.grid.brick()].map(|side| side.powi(3));
        let in_layer = (bricks.x * bricks.y) as usize;
        self.levels
            .par_chunks_exact_mut(in_layer * BORDERED.pow(3))
            .zip(self.corners.par_chunks_exact_mut(in_layer * CORNERS.pow(3)))
            .zip(self.highest.par_chunks_exact_mut(in_layer))
            .enumerate()
            .map_init(Smoother::default, |smoother, (layer, texels)| {
                let ((levels, corners), highest) = texels;
                let mut changed = Vec::new();
                let numbers = layer * in_layer..is_reached.len().min((layer + 1) * in_layer);
                for number in numbers.filter(|number| is_reached[*number]) {
                    let near = tree.around(number);
                    let times = near.map(|near| near.map_or(0.0, |near| sums[near]));
                    let around = near.map(|near| {
                        let near = near.filter(|near| sums[*near] > 0.0)?;
                        Some(&seconds[stays.index(near)?])
                    });
                    let mut smoothed = [0.0; BORDERED.pow(3)];
                    if around.iter().any(Option::is_some) {
                        smoother.smooth(&around, weights, &mut smoothed);
                    }
                    let smoothed = smoothed.map(|seconds| level(seconds / voxel));
                    // Rays skip bricks by this, so it must not be lower than what the texture has.
                    let most = f16::from_f32(smoothed.iter().copied().fold(0.0, f32::max));
                    highest[number % in_layer] = (most.to_f32() * 255.0).ceil() as u8;
                    let mut converted = [f16::ZERO; BORDERED.pow(3)];
                    converted.convert_from_f32_slice(&smoothed);
                    let at = place(number % in_layer, bricks);
                    // Most neighbors of a change are too far away from it to differ.
                    let is_changed = store::<BORDERED>(&converted, at, bricks, levels)
                        | store::<CORNERS>(&colors(&times, brick), at, bricks, corners);
                    if is_changed {
                        changed.push(number);
                    }
                }
                changed
            })
            .flatten()
            .collect()
    }

    /// Returns how many seconds each column of bricks has.
    fn columns(&self) -> Vec<f32> {
        let size = self.tree.blocks * SIDE as u32;
        let mut columns = vec![0.0; (size.x * size.z) as usize];
        for (place, seconds) in self.tree.places.iter().zip(&self.sums) {
            columns[place.x as usize + size.x as usize * place.z as usize] += seconds;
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

/// Returns the level at each corner of a brick, as the average of the bricks with time there.
///
/// `near` has the seconds in the brick and in its 26 neighbors, and `volume` is how large each is.
fn colors(near: &[f32; NEIGHBORS], volume: f32) -> [f16; CORNERS.pow(3)] {
    std::array::from_fn(|corner| {
        let at = [corner & 1, corner >> 1 & 1, corner >> 2];
        let meeting = (0..8).map(|by| {
            let at = [at[0] + (by & 1), at[1] + (by >> 1 & 1), at[2] + (by >> 2)];
            near[at[0] + 3 * (at[1] + 3 * at[2])]
        });
        let with_time = meeting.filter(|seconds| *seconds > 0.0);
        let (sum, count) = with_time.fold((0.0, 0.0), |(sum, count), seconds| {
            (sum + seconds, count + 1.0)
        });
        f16::from_f32(level(sum / (volume * f32::max(count, 1.0))))
    })
}

/// Writes a brick to its place in a layer of a texture, where it has `SPAN` values on each side.
///
/// `bricks` is how many the texture has on each axis. Returns whether anything there changed.
fn store<const SPAN: usize>(brick: &[f16], at: IVec3, bricks: UVec3, layer: &mut [f16]) -> bool {
    let row = bricks.x as usize * SPAN;
    let plane = row * bricks.y as usize * SPAN;
    let mut is_changed = false;
    let start = at.x as usize * SPAN + row * (at.y as usize * SPAN);
    for (index, values) in brick.as_chunks::<SPAN>().0.iter().enumerate() {
        let start = start + row * (index % SPAN) + plane * (index / SPAN);
        let texels = &mut layer[start..start + SPAN];
        is_changed |= texels != values;
        texels.copy_from_slice(values);
    }
    is_changed
}

#[cfg(test)]
mod tests {
    use glam::vec3;

    use lycan_recording::Moment;
    use lycan_recording::samples::recording;

    use super::*;
    use crate::tree::index;

    /// Returns someone who stands still, and someone else who runs past, for 20 captures a second.
    fn run(captures: u32) -> Recording {
        let players: Vec<_> = (0..captures)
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
        recording(&captures.collect::<Vec<_>>())
    }

    /// Returns what happens in 10 seconds, and voxels for it.
    fn build_all() -> (Recording, Voxels) {
        let recording = run(201);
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

    /// Has what the graphics card gets, which is only what a build says that it changed.
    struct Card {
        levels: Vec<f16>,
        corners: Vec<f16>,
        nodes: Vec<u32>,
    }

    impl Card {
        fn new(voxels: &Voxels) -> Self {
            Card {
                levels: vec![f16::ZERO; voxels.levels.len()],
                corners: vec![f16::ZERO; voxels.corners.len()],
                nodes: vec![0; voxels.nodes().len()],
            }
        }

        fn update(&mut self, voxels: &Voxels, build: &Build) {
            let size = voxels.bricks;
            for number in &build.changed {
                let start = place(*number, size).as_uvec3();
                for (side, from, to) in [
                    (BORDERED, &voxels.levels, &mut self.levels),
                    (CORNERS, &voxels.corners, &mut self.corners),
                ] {
                    for by in 0..side.pow(3) {
                        let by = place(by, UVec3::splat(side as u32)).as_uvec3();
                        let at = index(start * side as u32 + by, size * side as u32) as usize;
                        to[at] = from[at];
                    }
                }
            }
            for nodes in &build.nodes {
                self.nodes[nodes.clone()].copy_from_slice(&voxels.nodes()[nodes.clone()]);
            }
        }
    }

    #[test]
    fn growing_and_shrinking_step_by_step_equals_fresh_builds() {
        let (_, mut voxels) = build_all();
        let mut card = Card::new(&voxels);
        let runner = Some(vec![false, true]);
        for (from, to, players) in [
            (0, 0, None),
            (0, 2000, None),
            (0, 2050, None),
            (0, 9000, None),
            (4000, 9000, None),
            (4000, 9000, runner),
            (0, 3000, None),
            (0, 0, None),
            (0, 10_000, None),
        ] {
            let choice = Choice {
                time: Moment::from_millis(from)..Moment::from_millis(to),
                players,
            };
            let build = voxels.build(&choice, 3);
            card.update(&voxels, &build);
            let (_, mut fresh) = build_all();
            let first = fresh.build(&choice, 3);
            assert_eq!([build.voxels, build.columns], [first.voxels, first.columns]);
            assert!(card.levels == fresh.levels, "levels differ in {choice:?}");
            assert!(card.corners == fresh.corners, "colors differ in {choice:?}");
            assert!(card.nodes == fresh.nodes(), "nodes differ in {choice:?}");
        }
    }

    #[test]
    fn what_is_added_later_counts_like_everything_else() {
        let (recording, mut fresh) = build_all();
        let area = Area::find(&recording, MapId::default()).unwrap();
        let mut voxels = Voxels::new(&run(50), MapId::default(), &area, 0.125);
        let mut card = Card::new(&voxels);
        let runner = Choice {
            time: Moment::from_millis(4200)..Moment::from_millis(8700),
            players: Some(vec![false, true]),
        };
        for captures in [0..0, 50..51, 51..120, 120..201] {
            voxels.grow(&recording, MapId::default(), &area, captures);
            let build = voxels.build(&everything(), 3);
            card.update(&voxels, &build);
        }
        for choice in [everything(), runner] {
            let build = voxels.build(&choice, 3);
            card.update(&voxels, &build);
            let first = fresh.build(&choice, 3);
            // Stays are split where something was added, so sums are rounded differently.
            let near = |a: &[f16], b: &[f16]| {
                let mut pairs = a.iter().zip(b);
                pairs.all(|(a, b)| (a.to_f32() - b.to_f32()).abs() < 1e-3)
            };
            assert!(
                near(&card.levels, &fresh.levels),
                "levels differ in {choice:?}"
            );
            assert!(
                near(&card.corners, &fresh.corners),
                "colors differ in {choice:?}"
            );
            assert!((build.voxels[1] - first.voxels[1]).abs() < 1e-3);
            assert!(card.nodes == voxels.nodes());
        }
    }

    #[test]
    fn only_bricks_with_people_in_them_keep_their_time() {
        let (_, mut voxels) = build_all();
        voxels.build(&everything(), 3);
        let brick = |place| voxels.tree.find(voxels.grid.voxel(place) >> SIDE.ilog2());
        let there = brick(vec3(0.3, 0.3, 0.3)).unwrap();
        let beside = brick(vec3(-0.3, 0.3, 0.3)).unwrap();
        assert!(voxels.stays.index(there).is_some() && voxels.stays.index(beside).is_none());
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
