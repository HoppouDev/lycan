//! Tells who was in which voxel, when and for how long.

use std::ops::Range;
use std::time::Duration;

use glam::{IVec3, UVec3};
use lycan_recording::steps::{Piece, parts, steps};
use lycan_recording::{MapId, Moment, PlayerId, Recording};
use rayon::prelude::*;

use crate::area::Area;
use crate::grid::Grid;
use crate::tree::{CUBE, SIDE, Tree, index};

/// Is the time after which a stay is split.
///
/// A time range takes or leaves whole ones.
const LONGEST: Duration = Duration::from_secs(5);
/// Is the unit of a stay's length, which is so short that fast people still count.
const UNIT: Duration = Duration::from_micros(100);
/// Is how many of them make a second.
const UNITS: f32 = 10_000.0;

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

impl Stay {
    /// Returns the number of the brick that it is in.
    fn brick(&self) -> usize {
        self.voxel as usize / CUBE
    }
}

/// Says which stays count.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    /// Is the part of the recording in which they start.
    pub time: Range<Moment>,
    /// Tells for each player whether they count, or nothing when everyone does.
    pub players: Option<Vec<bool>>,
}

/// Has the stays of a whole recording, sorted by brick and then by time.
#[derive(Debug)]
pub(crate) struct Stays {
    list: Vec<Stay>,
    /// Has the numbers of the bricks that someone was in, in order.
    bricks: Vec<usize>,
    /// Is where the stays of each of them start, and at the end where the last ones end.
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
        list.par_sort_unstable_by_key(|stay| (stay.brick(), stay.start));
        let is_first =
            |index: &usize| *index == 0 || list[index - 1].brick() != list[*index].brick();
        let starts = (0..list.len()).into_par_iter().filter(is_first);
        let mut starts: Vec<usize> = starts.collect();
        let bricks = starts.iter().map(|start| list[*start].brick()).collect();
        starts.push(list.len());
        (
            tree,
            Stays {
                list,
                bricks,
                starts,
            },
        )
    }

    /// Returns the numbers of the bricks that someone was in, in order.
    pub(crate) fn bricks(&self) -> &[usize] {
        &self.bricks
    }

    /// Returns the stays in one of these bricks, in the order of time.
    fn of(&self, index: usize) -> &[Stay] {
        &self.list[self.starts[index]..self.starts[index + 1]]
    }

    /// Returns which stays in one of these bricks start in a time.
    ///
    /// `last` is what this returned for another time, or empty.
    pub(crate) fn within(
        &self,
        index: usize,
        time: &Range<Moment>,
        last: &Range<usize>,
    ) -> Range<usize> {
        let stays = self.of(index);
        let find = |moment: Moment, last: usize| {
            let is_before = |stay: &Stay| stay.start < moment;
            let (before, after) = stays.split_at(last);
            // Nearly always nothing changed, and seeing that is faster than searching.
            match before.last().is_none_or(is_before) && !after.first().is_some_and(is_before) {
                true => last,
                false => stays.partition_point(is_before),
            }
        };
        find(time.start, last.start)..find(time.end.max(time.start), last.end)
    }

    /// Writes the seconds that some stays in one of these bricks have in each of its voxels.
    ///
    /// `players` tells for each player whether they count, or nothing when everyone does.
    pub(crate) fn add_up(
        &self,
        index: usize,
        stays: Range<usize>,
        players: Option<&[bool]>,
        seconds: &mut [f32; CUBE],
    ) {
        seconds.fill(0.0);
        let is_chosen = |stay: &&Stay| {
            players.is_none_or(|players| players.get(stay.player.index()) == Some(&true))
        };
        for stay in self.of(index)[stays].iter().filter(is_chosen) {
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

/// Is the lowest and the highest voxel in a brick with any time in it.
type Visited = [IVec3; 2];

/// Returns the brick that a voxel is in.
fn brick_of(voxel: IVec3) -> IVec3 {
    voxel >> SIDE.ilog2()
}

fn widen(all: &mut Visited, [low, high]: Visited) {
    *all = [all[0].min(low), all[1].max(high)];
}

/// Returns which voxels have any time in them, for each brick that has some.
fn visited(recording: &Recording, map: MapId, area: &Area, grid: &Grid) -> Vec<Visited> {
    let mut visits: Vec<Visited> = parts(recording)
        .into_par_iter()
        .flat_map_iter(|part| part_visits(recording, map, part, area, grid))
        .collect();
    let brick = |visited: &Visited| brick_of(visited[0]);
    visits.par_sort_unstable_by_key(|visited| brick(visited).to_array());
    // Sorting is faster than a map of bricks, because it runs in parallel.
    let bricks = visits.chunk_by(|a, b| brick(a) == brick(b));
    let merged = bricks.map(|visits| {
        let mut all = visits[0];
        for visited in visits {
            widen(&mut all, *visited);
        }
        all
    });
    merged.collect()
}

/// Returns which voxels someone was in, each time that they came into a brick.
fn part_visits(
    recording: &Recording,
    map: MapId,
    part: Range<usize>,
    area: &Area,
    grid: &Grid,
) -> Vec<Visited> {
    let mut visits = Vec::new();
    let mut last: Vec<Option<Visited>> = vec![None; recording.names().len()];
    pieces_inside(recording, map, part, area, grid.voxel, |player, piece| {
        let Some(piece) = piece else { return };
        let voxel = grid.voxel(piece.middle);
        let last = &mut last[player.index()];
        match last {
            Some(visited) if brick_of(visited[0]) == brick_of(voxel) => {
                widen(visited, [voxel; 2]);
            }
            _ => visits.extend(last.replace([voxel; 2])),
        }
    });
    visits.extend(last.into_iter().flatten());
    visits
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
        let same = last.filter(|last| brick_of(last.voxel) == brick_of(voxel));
        let brick = same.map(|last| last.brick);
        *open = brick
            .or_else(|| tree.find(brick_of(voxel)))
            .map(|brick| Open {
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
    use glam::vec3;

    use lycan_recording::samples::recording;

    use super::*;

    /// Returns the seconds of a choice in all voxels.
    fn seconds(stays: &Stays, choice: &Choice) -> f32 {
        let mut brick = [0.0; CUBE];
        let bricks = 0..stays.bricks().len();
        bricks
            .map(|index| {
                let chosen = stays.within(index, &choice.time, &(0..0));
                stays.add_up(index, chosen, choice.players.as_deref(), &mut brick);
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
            let (_, stays) = Stays::find(&recording, MapId::default(), &area, &grid);
            let count = |time: Range<u32>, players| {
                let time = Moment::from_millis(time.start)..Moment::from_millis(time.end);
                seconds(&stays, &Choice { time, players })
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
        let index_of_brick = stays.bricks().binary_search(&brick).unwrap();
        let mut seconds = [0.0; CUBE];
        let all = 0..stays.of(index_of_brick).len();
        stays.add_up(index_of_brick, all, None, &mut seconds);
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
