//! Packs the tree of bricks for the shader, with how far a ray can jump from each empty place.

use bevy::math::{IVec3, UVec3};
use rayon::prelude::*;

use super::tree::{CUBE, SIDE, Tree, index, neighbors, place};

/// Marks a block without any time in it.
const EMPTY: u32 = 1 << 31;
/// Is where the highest level of a brick starts, after 8 bits for its place on each axis.
const HIGHEST: u32 = 24;
/// Is how many bits tell how far a box of empty bricks reaches in each of the 6 directions.
const BRICK_BITS: u32 = 4;
/// Is the same for a box of empty blocks.
const BLOCK_BITS: u32 = 5;
/// Is the side of a block together with the ones around it, in bricks.
const WINDOW: u32 = 3 * SIDE as u32;

/// Has a bit for each brick with time in a block, in one number for each layer.
type Filled = [u64; SIDE];

/// Returns the nodes of a tree as the shader needs them.
///
/// `bricks` is how many the textures have on each axis, and `highest` has the highest level of each
/// brick. A brick becomes its place in the textures with its highest level. One without any time
/// becomes the box of empty bricks around it, and a block without any the box of empty blocks.
pub(crate) fn pack(tree: &Tree, bricks: UVec3, highest: &[u8]) -> Vec<u32> {
    let count = tree.blocks.element_product() as usize;
    let mut nodes = tree.nodes.clone();
    let (blocks, entries) = nodes.split_at_mut(count);
    let highest_of = |entry: u32| match entry {
        0 => 0,
        _ => highest[entry as usize - 1],
    };
    let filled: Vec<Filled> = entries
        .par_chunks_exact(CUBE)
        .map(|entries| {
            let (layers, _) = entries.as_chunks::<{ SIDE * SIDE }>();
            std::array::from_fn(|z| {
                let entries = layers[z].iter().rev();
                entries.fold(0, |bits, entry| {
                    bits << 1 | u64::from(highest_of(*entry) > 0)
                })
            })
        })
        .collect();
    let find = |place: IVec3| {
        let is_inside = place.min_element() >= 0 && place.as_uvec3().cmplt(tree.blocks).all();
        let start = is_inside.then(|| tree.nodes[index(place.as_uvec3(), tree.blocks) as usize])?;
        filled.get((start as usize).checked_sub(count)? / CUBE)
    };

    // The bricks of blocks are in the same order as the blocks.
    let with_bricks: Vec<usize> = (0..count).filter(|block| blocks[*block] != 0).collect();
    entries
        .par_chunks_exact_mut(CUBE)
        .zip(&with_bricks)
        .for_each(|(entries, block)| {
            let around = window(place(*block, tree.blocks), find);
            for (number, entry) in entries.iter_mut().enumerate() {
                *entry = match highest_of(*entry) {
                    0 => {
                        let at = place(number, UVec3::splat(SIDE as u32)) + SIDE as i32;
                        around.grow(at.as_uvec3(), BRICK_BITS)
                    }
                    highest => {
                        let at = place(*entry as usize - 1, bricks).as_uvec3();
                        at.x | at.y << 8 | at.z << 16 | u32::from(highest) << HIGHEST
                    }
                };
            }
        });
    let is_filled = |place: UVec3| {
        find(place.as_ivec3()).is_some_and(|layers| layers.iter().any(|bits| *bits != 0))
    };
    let all = Counts::new(tree.blocks, is_filled);
    blocks
        .par_iter_mut()
        .enumerate()
        .for_each(|(number, node)| {
            let at = place(number, tree.blocks).as_uvec3();
            if !is_filled(at) {
                *node = EMPTY | all.grow(at, BLOCK_BITS);
            }
        });
    nodes
}

/// Counts the bricks with time in a block and the ones around it.
fn window<'a>(block: IVec3, find: impl Fn(IVec3) -> Option<&'a Filled>) -> Counts {
    let near: Vec<Option<&Filled>> = neighbors().map(|by| find(block + by)).collect();
    let side = SIDE as u32;
    Counts::new(UVec3::splat(WINDOW), |at| {
        let brick = at % side;
        near[index(at / side, UVec3::splat(3)) as usize]
            .is_some_and(|layers| layers[brick.z as usize] >> (brick.x + side * brick.y) & 1 != 0)
    })
}

/// Knows how much of any box is filled.
struct Counts {
    size: UVec3,
    /// Has the number of filled places before each corner on all axes.
    before: Vec<u32>,
}

impl Counts {
    fn new(size: UVec3, is_filled: impl Fn(UVec3) -> bool) -> Self {
        let corners = size + 1;
        let mut before = vec![0; corners.element_product() as usize];
        let [row, layer] = [corners.x, corners.x * corners.y].map(|step| step as usize);
        for z in 0..size.z {
            for y in 0..size.y {
                let mut in_row = 0;
                for x in 0..size.x {
                    let at = UVec3::new(x, y, z);
                    in_row += u32::from(is_filled(at));
                    let corner = index(at + 1, corners) as usize;
                    before[corner] = in_row + before[corner - row] + before[corner - layer]
                        - before[corner - row - layer];
                }
            }
        }
        Counts { size, before }
    }

    /// Returns whether nothing is filled from the corner `low` to the corner `high`.
    fn is_empty(&self, low: UVec3, high: UVec3) -> bool {
        let before = |x, y, z| self.before[index(UVec3::new(x, y, z), self.size + 1) as usize];
        let up_to = |x, y| before(x, y, high.z) - before(x, y, low.z);
        up_to(high.x, high.y) + up_to(low.x, low.y) == up_to(low.x, high.y) + up_to(high.x, low.y)
    }

    /// Returns how far an empty box around a place reaches, with this many bits for each direction.
    ///
    /// The three directions to lower places come first. A box can be flat, so rays that go along
    /// the ground jump far although they are close to it.
    fn grow(&self, at: UVec3, bits: u32) -> u32 {
        let most = (1 << bits) - 1;
        let (mut low, mut high) = (at, at + 1);
        let mut is_open = [true; 6];
        while is_open.contains(&true) {
            for axis in 0..3 {
                if is_open[axis] {
                    let mut end = high;
                    end[axis] = low[axis];
                    let mut start = low;
                    start[axis] = low[axis].saturating_sub(1);
                    is_open[axis] =
                        low[axis] > 0 && at[axis] - low[axis] < most && self.is_empty(start, end);
                    low[axis] -= u32::from(is_open[axis]);
                }
                if is_open[axis + 3] {
                    let mut start = low;
                    start[axis] = high[axis];
                    let mut end = high;
                    end[axis] = (high[axis] + 1).min(self.size[axis]);
                    is_open[axis + 3] = high[axis] < self.size[axis]
                        && high[axis] - at[axis] <= most
                        && self.is_empty(start, end);
                    high[axis] += u32::from(is_open[axis + 3]);
                }
            }
        }
        let reach = [at - low, high - at - 1]
            .map(|reach| reach.to_array())
            .concat();
        reach
            .iter()
            .rev()
            .fold(0, |packed, reach| packed << bits | reach)
    }
}

#[cfg(test)]
mod tests {
    use bevy::math::{ivec3, uvec3};

    use super::*;

    const BLOCKS: UVec3 = uvec3(5, 2, 3);
    const BRICKS: UVec3 = uvec3(7, 7, 9);

    /// Returns a tree with bricks in a few places, of which some have no time in them.
    fn tree() -> (Tree, Vec<u8>) {
        let visited: Vec<[IVec3; 2]> = [ivec3(3, 4, 5), ivec3(60, 70, 64), ivec3(310, 100, 130)]
            .map(|voxel| [voxel, voxel + 3])
            .to_vec();
        let tree = Tree::new(BLOCKS, &visited);
        let highest = (0..tree.places.len()).map(|number| (number * 37 % 5 * 60) as u8);
        let highest = highest.collect();
        (tree, highest)
    }

    #[test]
    fn a_packed_brick_has_its_place_and_its_highest_level() {
        let (tree, highest) = tree();
        let nodes = pack(&tree, BRICKS, &highest);
        assert!(highest.contains(&0));
        for (number, at) in tree.places.iter().enumerate() {
            let (block, brick) = (at.as_uvec3() / 8, at.as_uvec3() % 8);
            let start = nodes[index(block, BLOCKS) as usize];
            if highest[number] == 0 {
                continue;
            }
            let entry = nodes[(start + index(brick, UVec3::splat(8))) as usize];
            let texel = uvec3(entry & 255, entry >> 8 & 255, entry >> 16 & 255);
            assert_eq!(texel.as_ivec3(), place(number, BRICKS));
            assert_eq!(entry >> HIGHEST, u32::from(highest[number]));
        }
    }

    /// Returns the corners of the box around a place that a node tells.
    fn unpack(at: IVec3, packed: u32, bits: u32) -> [IVec3; 2] {
        let reach = |from: u32| {
            let part = |axis: u32| (packed >> ((from + axis) * bits) & ((1 << bits) - 1)) as i32;
            IVec3::new(part(0), part(1), part(2))
        };
        [at - reach(0), at + reach(3)]
    }

    #[test]
    fn a_jump_never_crosses_time_and_goes_as_far_as_it_can() {
        let (tree, highest) = tree();
        let nodes = pack(&tree, BRICKS, &highest);
        let filled: Vec<IVec3> = tree
            .places
            .iter()
            .zip(&highest)
            .filter_map(|(at, highest)| (*highest > 0).then_some(*at))
            .collect();
        let check = |at: IVec3, packed: u32, side: i32, bits: u32| {
            let [low, high] = unpack(at, packed, bits);
            let is_empty = |low: IVec3, high: IVec3| {
                let is_in = |other: &IVec3| {
                    let other = other / side;
                    other.cmpge(low).all() && other.cmple(high).all()
                };
                !filled.iter().any(is_in)
            };
            assert!(is_empty(low, high), "{low} to {high} around {at}");
            // Nothing but time, the walls and the number of bits holds a box back.
            for axis in 0..3 {
                let (mut low, mut high) = (low, high);
                let is_done = at[axis] - low[axis] >= 8 || low[axis] == 0;
                low[axis] -= 1;
                assert!(is_done || !is_empty(low, high), "{at} could reach {low}");
                low[axis] += 1;
                let most = (BLOCKS.as_ivec3() * 8 / side)[axis] - 1;
                let is_done = high[axis] - at[axis] >= 8 || high[axis] >= most;
                high[axis] += 1;
                assert!(is_done || !is_empty(low, high), "{at} could reach {high}");
            }
        };
        let bricks = BLOCKS * 8;
        let (mut in_blocks, mut in_bricks) = (0, 0);
        for at in (0..bricks.element_product() as usize).map(|number| place(number, bricks)) {
            let node = nodes[index(at.as_uvec3() / 8, BLOCKS) as usize];
            if node & EMPTY != 0 {
                check(at / 8, node & !EMPTY, 8, BLOCK_BITS);
                in_blocks += 1;
                continue;
            }
            let entry = nodes[(node + index(at.as_uvec3() % 8, UVec3::splat(8))) as usize];
            if entry >> HIGHEST == 0 {
                check(at, entry, 1, BRICK_BITS);
                in_bricks += 1;
            }
        }
        assert!(in_blocks > 0 && in_bricks > 0);
    }

    #[test]
    fn without_any_time_a_ray_jumps_out_of_the_volume() {
        let (tree, highest) = tree();
        let nodes = pack(&tree, BRICKS, &vec![0; highest.len()]);
        let blocks = &nodes[..BLOCKS.element_product() as usize];
        for (number, node) in blocks.iter().enumerate() {
            assert_ne!(node & EMPTY, 0);
            let corners = unpack(place(number, BLOCKS), node & !EMPTY, BLOCK_BITS);
            assert_eq!(corners, [IVec3::ZERO, BLOCKS.as_ivec3() - 1]);
        }
    }
}
