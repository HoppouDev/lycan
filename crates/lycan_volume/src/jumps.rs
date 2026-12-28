//! Packs the tree of bricks for the shader, with how far a ray can jump from each empty place.

use std::array;

use glam::{IVec3, UVec3};
use rayon::prelude::*;

use crate::counts::Counts;
use crate::tree::{CUBE, SIDE, Tree, index, neighbors, place};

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

/// Returns the nodes of a tree as the shader needs them.
///
/// `bricks` is how many the textures have on each axis, and `highest` has the highest level of each
/// brick. A brick becomes its place in the textures with its highest level. One without any time
/// becomes the box of empty bricks around it, and a block without any the box of empty blocks.
pub(crate) fn pack(tree: &Tree, bricks: UVec3, highest: &[u8]) -> Vec<u32> {
    let filled = Filled::new(tree, highest);
    let mut nodes = tree.nodes.clone();
    let count = tree.block_count();
    let (blocks, entries) = nodes.split_at_mut(count);
    // The bricks of blocks are in the same order as the blocks.
    let with_bricks: Vec<usize> = (0..count).filter(|block| blocks[*block] != 0).collect();
    entries
        .par_chunks_exact_mut(CUBE)
        .zip(&with_bricks)
        .for_each(|(entries, block)| {
            let around = filled.around(place(*block, tree.blocks));
            for (number, entry) in entries.iter_mut().enumerate() {
                *entry = match highest_of(*entry, highest) {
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
    let all = Counts::new(tree.blocks, |block| filled.has_time(block));
    blocks
        .par_iter_mut()
        .enumerate()
        .for_each(|(number, node)| {
            let at = place(number, tree.blocks).as_uvec3();
            if !filled.has_time(at) {
                *node = EMPTY | all.grow(at, BLOCK_BITS);
            }
        });
    nodes
}

/// Returns the highest level of the brick with an entry, which is 0 for a missing one.
fn highest_of(entry: u32, highest: &[u8]) -> u8 {
    match entry {
        0 => 0,
        _ => highest[entry as usize - 1],
    }
}

/// Has a bit for each brick with time in a block, in one number for each layer.
type Layers = [u64; SIDE];

/// Knows which bricks have any time in them.
struct Filled<'a> {
    tree: &'a Tree,
    /// Is in the order of the blocks that have bricks.
    layers: Vec<Layers>,
}

impl<'a> Filled<'a> {
    fn new(tree: &'a Tree, highest: &[u8]) -> Self {
        let entries = &tree.nodes[tree.block_count()..];
        let layers = entries.par_chunks_exact(CUBE).map(|entries| {
            let (layers, _) = entries.as_chunks::<{ SIDE * SIDE }>();
            array::from_fn(|z| {
                let entries = layers[z].iter().rev();
                entries.fold(0, |bits, entry| {
                    bits << 1 | u64::from(highest_of(*entry, highest) > 0)
                })
            })
        });
        Filled {
            tree,
            layers: layers.collect(),
        }
    }

    /// Returns the bricks of a block, if it has any.
    fn block(&self, place: IVec3) -> Option<&Layers> {
        let blocks = self.tree.blocks;
        if place.min_element() < 0 || place.as_uvec3().cmpge(blocks).any() {
            return None;
        }
        let start = self.tree.nodes[index(place.as_uvec3(), blocks) as usize] as usize;
        let entry = start.checked_sub(self.tree.block_count())?;
        self.layers.get(entry / CUBE)
    }

    /// Returns whether a block has any time in it.
    fn has_time(&self, block: UVec3) -> bool {
        let layers = self.block(block.as_ivec3());
        layers.is_some_and(|layers| layers.iter().any(|bits| *bits != 0))
    }

    /// Counts the bricks with time in a block and the ones around it.
    fn around(&self, block: IVec3) -> Counts {
        let near: Vec<Option<&Layers>> = neighbors().map(|by| self.block(block + by)).collect();
        let side = SIDE as u32;
        Counts::new(UVec3::splat(WINDOW), |at| {
            let brick = at % side;
            near[index(at / side, UVec3::splat(3)) as usize].is_some_and(|layers| {
                layers[brick.z as usize] >> (brick.x + side * brick.y) & 1 != 0
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use glam::{ivec3, uvec3};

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
