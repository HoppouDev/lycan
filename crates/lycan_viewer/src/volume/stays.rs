//! Tells who was in which voxel, when and for how long.

use std::ops::Range;
use std::time::Duration;

use bevy::math::{IVec3, UVec3, Vec3};
use bevy::platform::collections::HashMap;
use lycan_recording::steps::{Piece, parts, steps};
use lycan_recording::{MapId, Moment, PlayerId, Recording};
use rayon::prelude::*;

use super::area::Area;
use super::tree::{CUBE, SIDE, Tree, index};

/// Is the time after which a stay is split.
///
/// A time range takes or leaves whole ones.
const LONGEST: Duration = Duration::from_secs(5);
/// Is the unit of a stay's length, which is so short that fast people still count.
const UNIT: Duration = Duration::from_micros(100);
/// Is how many of them make a second.
const UNITS: f32 = 10_000.0;

/// Says how to divide a part of the world into voxels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Grid {
    /// Is the lowest corner in meters.
    pub(crate) low: Vec3,
    /// Is the side of a voxel in meters.
    pub(crate) voxel: f32,
    /// Is how many blocks there are on each axis.
    pub(crate) blocks: UVec3,
}

impl Grid {
    /// Creates a grid that covers an area, with room for the neighbors of its bricks.
    pub(crate) fn new(area: &Area, voxel: f32) -> Self {
        let brick = voxel * SIDE as f32;
        let low = area.low.as_vec3() - brick;
        let size = area.high.as_vec3() + brick - low;
        Grid {
            low,
            voxel,
            blocks: (size / (brick * SIDE as f32)).ceil().as_uvec3(),
        }
    }

    /// Returns the voxel around a place in meters, counted from the lowest corner.
    fn voxel(&self, place: Vec3) -> IVec3 {
        ((place - self.low) / self.voxel).floor().as_ivec3()
    }
}

/// Is an uninterrupted time of a person in a voxel.
#[derive(Clone, Copy, Debug)]
struct Stay {
    /// Is the number of the brick times [`CUBE`], and then the voxel in it.
    voxel: u32,
    start: Moment,
    player: PlayerId,
    /// Is how many times it took a [`UNIT`].
    length: u16,
}

/// Says which stays count.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Choice {
    /// Is the part of the recording in which they start.
    pub(crate) time: Range<Moment>,
    /// Tells for each player whether they count, or nothing when everyone does.
    pub(crate) players: Option<Vec<bool>>,
}

impl Choice {
    fn takes(&self, stay: &Stay) -> bool {
        let is_chosen = |players: &Vec<bool>| players.get(stay.player.index()) == Some(&true);
        self.time.contains(&stay.start) && self.players.as_ref().is_none_or(is_chosen)
    }
}

/// Has the stays of a whole recording, sorted by voxel.
#[derive(Debug)]
pub(crate) struct Stays {
    list: Vec<Stay>,
    /// Is where the stays of each brick start, and at the end where the last ones end.
    starts: Vec<usize>,
}

impl Stays {
    /// Finds the bricks that people were in, and their stays.
    pub(crate) fn find(
        recording: &Recording,
        map: MapId,
        area: &Area,
        grid: &Grid,
    ) -> (Tree, Self) {
        let tree = Tree::new(grid.blocks, &visited(recording, map, area, grid));
        let mut list: Vec<Stay> = parts(recording)
            .into_par_iter()
            .flat_map_iter(|part| part_stays(recording, map, part, area, grid, &tree))
            .collect();
        list.par_sort_unstable_by_key(|stay| stay.voxel);
        let starts = (0..=tree.places.len()).into_par_iter();
        let starts =
            starts.map(|brick| list.partition_point(|stay| (stay.voxel as usize) < brick * CUBE));
        (
            tree,
            Stays {
                starts: starts.collect(),
                list,
            },
        )
    }

    /// Writes the seconds of the chosen stays in each voxel of a brick.
    pub(crate) fn add_up(&self, brick: usize, choice: &Choice, seconds: &mut [f32; CUBE]) {
        seconds.fill(0.0);
        let stays = &self.list[self.starts[brick]..self.starts[brick + 1]];
        for stay in stays.iter().filter(|stay| choice.takes(stay)) {
            seconds[stay.voxel as usize % CUBE] += f32::from(stay.length) / UNITS;
        }
    }
}

/// Goes through the pieces of a part of the recording that are in the area.
///
/// `each` gets the player with each piece, or without one when a player left the area.
fn pieces_inside(
    recording: &Recording,
    map: MapId,
    part: Range<usize>,
    area: &Area,
    size: f32,
    mut each: impl FnMut(PlayerId, Option<Piece>),
) {
    // People stay in a cube for a while, which spares looking it up each time.
    let mut last = vec![(IVec3::MAX, false); recording.names().len()];
    steps(recording, map, part, |step| {
        let last = &mut last[step.player.index()];
        for piece in step.pieces(size) {
            let cube = piece.middle.floor().as_ivec3();
            if last.0 != cube {
                *last = (cube, area.contains(piece.middle));
            }
            each(step.player, last.1.then_some(piece));
        }
    });
}

/// Returns the lowest and the highest voxel with any time in it, for each brick that has some.
fn visited(recording: &Recording, map: MapId, area: &Area, grid: &Grid) -> Vec<[IVec3; 2]> {
    let add = |bricks: &mut HashMap<IVec3, [IVec3; 2]>, [low, high]: [IVec3; 2]| {
        let visited = bricks.entry(low >> SIDE.ilog2()).or_insert([low, high]);
        *visited = [visited[0].min(low), visited[1].max(high)];
    };
    let bricks = parts(recording)
        .into_par_iter()
        .map(|part| {
            let mut bricks = HashMap::default();
            pieces_inside(recording, map, part, area, grid.voxel, |_, piece| {
                if let Some(piece) = piece {
                    add(&mut bricks, [grid.voxel(piece.middle); 2]);
                }
            });
            bricks
        })
        .reduce(HashMap::default, |mut all, part| {
            part.into_values()
                .for_each(|visited| add(&mut all, visited));
            all
        });
    bricks.into_values().collect()
}

/// Is a stay that may still go on.
#[derive(Clone, Copy, Debug)]
struct Open {
    voxel: IVec3,
    brick: usize,
    start: Moment,
    length: Duration,
}

impl Open {
    fn close(self, player: PlayerId) -> Stay {
        let voxel = self.voxel.rem_euclid(IVec3::splat(SIDE as i32));
        let voxel = index(voxel.as_uvec3(), UVec3::splat(SIDE as u32));
        Stay {
            voxel: (self.brick * CUBE) as u32 + voxel,
            start: self.start,
            player,
            length: self.length.div_duration_f64(UNIT).round() as u16,
        }
    }
}

/// Returns the stays in a part of the recording.
fn part_stays(
    recording: &Recording,
    map: MapId,
    part: Range<usize>,
    area: &Area,
    grid: &Grid,
    tree: &Tree,
) -> Vec<Stay> {
    let mut stays = Vec::new();
    let mut open: Vec<Option<Open>> = vec![None; recording.names().len()];
    pieces_inside(recording, map, part, area, grid.voxel, |player, piece| {
        let open = &mut open[player.index()];
        let voxel = piece.map(|piece| grid.voxel(piece.middle));
        if let (Some(stay), Some(piece)) = (&mut *open, piece)
            && Some(stay.voxel) == voxel
            && stay.length + piece.length <= LONGEST
        {
            stay.length += piece.length;
            return;
        }
        let last = open.take();
        stays.extend(last.map(|stay| stay.close(player)));
        let (Some(piece), Some(voxel)) = (piece, voxel) else {
            return;
        };
        let place = |voxel: IVec3| voxel >> SIDE.ilog2();
        let same = last.filter(|last| place(last.voxel) == place(voxel));
        let brick = same.map(|last| last.brick);
        *open = brick.or_else(|| tree.find(place(voxel))).map(|brick| Open {
            voxel,
            brick,
            start: piece.start,
            length: piece.length,
        });
    });
    let rest = recording.players().zip(open);
    stays.extend(rest.filter_map(|(player, stay)| Some(stay?.close(player))));
    stays
}

#[cfg(test)]
mod tests {
    use bevy::math::vec3;

    use lycan_recording::samples::recording;

    use super::*;

    /// Returns the seconds of a choice in all voxels.
    fn seconds(stays: &Stays, tree: &Tree, choice: &Choice) -> f32 {
        let mut brick = [0.0; CUBE];
        let bricks = 0..tree.places.len();
        bricks
            .map(|number| {
                stays.add_up(number, choice, &mut brick);
                brick.iter().sum::<f32>()
            })
            .sum()
    }

    /// Returns two people who are recorded for 20 seconds, of whom the first one walks.
    fn walk() -> Recording {
        let players: Vec<_> = (0..=400)
            .map(|i| {
                let x = i as f32 * 0.2;
                [(0, vec3(x, 0.3, 0.3)), (1, vec3(0.3, 0.3, 5.3))]
            })
            .collect();
        let captures = (0..)
            .zip(&players)
            .map(|(i, players)| (i * 50, 0, &players[..]));
        recording(&captures.collect::<Vec<_>>())
    }

    #[test]
    fn a_choice_counts_its_time_and_people_only() {
        let recording = walk();
        let area = Area::find(&recording, MapId::default()).unwrap();
        for voxel in [0.25, 0.125, 0.0625] {
            let grid = Grid::new(&area, voxel);
            let (tree, stays) = Stays::find(&recording, MapId::default(), &area, &grid);
            let count = |time: Range<u32>, players| {
                let time = Moment::from_millis(time.start)..Moment::from_millis(time.end);
                seconds(&stays, &tree, &Choice { time, players })
            };
            // A time range takes or leaves whole stays, so its ends are not exact.
            let near = |a: f32, b: f32| assert!((a - b).abs() < 0.5, "{a} is not {b} at {voxel}");
            near(count(0..u32::MAX, None), 40.0);
            near(count(0..u32::MAX, Some(vec![true])), 20.0);
            near(count(0..u32::MAX, Some(vec![false, true])), 20.0);
            near(count(0..u32::MAX, Some(vec![])), 0.0);
            near(count(5000..15_000, None), 20.0);
            near(count(7000..7000, None), 0.0);
        }
    }

    #[test]
    fn time_is_where_people_were() {
        let recording = walk();
        let area = Area::find(&recording, MapId::default()).unwrap();
        let grid = Grid::new(&area, 0.125);
        let (tree, stays) = Stays::find(&recording, MapId::default(), &area, &grid);
        let place = vec3(0.3, 0.3, 5.3);
        let voxel = grid.voxel(place);
        let brick = tree.find(voxel >> 3).unwrap();
        let mut seconds = [0.0; CUBE];
        let choice = Choice {
            time: Moment::BEGIN..Moment::MAX,
            players: None,
        };
        stays.add_up(brick, &choice, &mut seconds);
        let at = index((voxel & 7).as_uvec3(), UVec3::splat(8)) as usize;
        assert!((seconds[at] - 20.0).abs() < 1e-2);
        assert!((seconds.iter().sum::<f32>() - 20.0).abs() < 1e-2);
    }

    #[test]
    fn a_grid_has_room_around_the_area() {
        let recording = walk();
        let area = Area::find(&recording, MapId::default()).unwrap();
        for voxel in [0.25, 0.125, 0.0625] {
            let grid = Grid::new(&area, voxel);
            let brick = voxel * SIDE as f32;
            let high = grid.low + grid.blocks.as_vec3() * brick * SIDE as f32;
            assert!(grid.low.cmple(area.low.as_vec3() - brick).all());
            assert!(high.cmpge(area.high.as_vec3() + brick).all());
        }
    }
}
