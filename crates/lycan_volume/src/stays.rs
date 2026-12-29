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

/// Has the stays of a recording, which can grow.
#[derive(Debug)]
pub(crate) struct Stays {
    /// Has those that were found at once, sorted by brick and then by time.
    list: Vec<Stay>,
    /// Has the bricks that someone was in.
    visited: Vec<Visited>,
    /// Is where in there each brick is, or missing where nobody was.
    ///
    /// Time only spreads to more than half of all bricks.
    indices: Vec<Option<u32>>,
}

/// Is a brick that someone was in.
#[derive(Debug)]
struct Visited {
    number: usize,
    /// Says which of the stays that were found at once are in it.
    first: Range<usize>,
    /// Has the stays that were added after those.
    later: Vec<Stay>,
}

impl Stays {
    /// Finds all stays in an area, and creates the bricks that there can ever be any in.
    pub(crate) fn find(
        recording: &Recording,
        map: MapId,
        area: &Area,
        grid: &Grid,
    ) -> (Tree, Self) {
        let cubes: Vec<_> = area.cubes().map(|cube| grid.voxels(cube)).collect();
        let tree = Tree::new(grid.blocks, &cubes);
        let mut list: Vec<Stay> = parts(recording)
            .into_par_iter()
            .flat_map_iter(|part| part_stays(recording, map, part, area, grid, &tree))
            .collect();
        list.par_sort_unstable_by_key(|stay| (stay.brick(), stay.start));
        let is_first =
            |index: &usize| *index == 0 || list[index - 1].brick() != list[*index].brick();
        let starts = (0..list.len()).into_par_iter().filter(is_first);
        let mut starts: Vec<usize> = starts.collect();
        starts.push(list.len());
        let visited = starts.windows(2).map(|ends| Visited {
            number: list[ends[0]].brick(),
            first: ends[0]..ends[1],
            later: Vec::new(),
        });
        let mut stays = Stays {
            visited: visited.collect(),
            indices: vec![None; tree.places.len()],
            list,
        };
        for (index, brick) in (0..).zip(&stays.visited) {
            stays.indices[brick.number] = Some(index);
        }
        (tree, stays)
    }

    /// Adds the stays in some captures, which have to come after all others.
    ///
    /// The area, the grid and the tree have to be the same as before.
    pub(crate) fn grow(
        &mut self,
        recording: &Recording,
        map: MapId,
        captures: Range<usize>,
        area: &Area,
        grid: &Grid,
        tree: &Tree,
    ) {
        let mut stays = part_stays(recording, map, captures, area, grid, tree);
        // They come in the order in which they end.
        stays.sort_unstable_by_key(|stay| stay.start);
        for stay in stays {
            let number = stay.brick();
            let index = self.indices[number].get_or_insert_with(|| {
                self.visited.push(Visited {
                    number,
                    first: 0..0,
                    later: Vec::new(),
                });
                self.visited.len() as u32 - 1
            });
            self.visited[*index as usize].later.push(stay);
        }
    }

    /// Counts the bricks that someone was in.
    pub(crate) fn len(&self) -> usize {
        self.visited.len()
    }

    /// Returns the number of one of these bricks.
    pub(crate) fn brick(&self, index: usize) -> usize {
        self.visited[index].number
    }

    /// Returns which of these bricks has a number, unless nobody was there.
    pub(crate) fn index(&self, brick: usize) -> Option<usize> {
        self.indices[brick].map(|index| index as usize)
    }

    /// Returns the stays in one of these bricks, first those that were found at once.
    fn of(&self, index: usize) -> [&[Stay]; 2] {
        let brick = &self.visited[index];
        [&self.list[brick.first.clone()], &brick.later]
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
        let [first, later] = self.of(index);
        let get = |at: usize| first.get(at).or_else(|| later.get(at - first.len()));
        let find = |moment: Moment, last: usize| {
            let is_before = |stay: &Stay| stay.start < moment;
            let is_after_others = last == 0 || get(last - 1).is_some_and(is_before);
            // Nearly always nothing changed, and seeing that is faster than searching.
            match is_after_others && !get(last).is_some_and(is_before) {
                true => last,
                false => first.partition_point(is_before) + later.partition_point(is_before),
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
        let [first, later] = self.of(index);
        let split = |at: usize| (at.min(first.len()), at.saturating_sub(first.len()));
        let (start, end) = (split(stays.start), split(stays.end));
        let stays = [&first[start.0..end.0], &later[start.1..end.1]];
        for stay in stays.into_iter().flatten().filter(is_chosen) {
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

/// Returns the brick that a voxel is in.
fn brick_of(voxel: IVec3) -> IVec3 {
    voxel >> SIDE.ilog2()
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
        let bricks = 0..stays.len();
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
        let visited = stays.index(brick).unwrap();
        let mut seconds = [0.0; CUBE];
        let all = stays.within(visited, &(Moment::BEGIN..Moment::MAX), &(0..0));
        stays.add_up(visited, all, None, &mut seconds);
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
