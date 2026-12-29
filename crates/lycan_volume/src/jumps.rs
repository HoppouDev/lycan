//! Packs the tree of bricks for the shader, with how far a ray can jump from each empty place.

use std::ops::Range;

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
/// Is the number of bricks in a layer of a block.
const LAYER: usize = SIDE * SIDE;

/// Has a bit for each brick with time in a block, in one number for each layer.
type Layers = [u64; SIDE];

/// Has the nodes of a tree as the shader needs them.
///
/// A brick becomes its place in the textures with its highest level. One without any time becomes
/// the box of empty bricks around it, and a block without any the box of empty blocks.
#[derive(Debug)]
pub(crate) struct Jumps {
    nodes: Vec<u32>,
    /// Has the numbers of the blocks with bricks, in the order that their bricks have.
    blocks: Vec<usize>,
    /// Has the bricks with time in each of them.
    filled: Vec<Layers>,
    /// Is set until everything was packed once.
    is_new: bool,
}

/// Is what has to be packed again in a block.
#[derive(Clone, Copy, Debug, Default)]
struct Stale {
    /// Is set when a brick may have another level.
    levels: bool,
    /// Is set when a brick in it or next to it got its first time, or lost all of it.
    jumps: bool,
}

impl Jumps {
    pub(crate) fn new(tree: &Tree) -> Self {
        let with_bricks = (0..tree.block_count()).filter(|block| tree.nodes[*block] != 0);
        let blocks: Vec<usize> = with_bricks.collect();
        Jumps {
            nodes: vec![0; tree.nodes.len()],
            filled: vec![[0; SIDE]; blocks.len()],
            blocks,
            is_new: true,
        }
    }

    pub(crate) fn nodes(&self) -> &[u32] {
        &self.nodes
    }

    /// Packs what these bricks change, and returns which nodes that are.
    ///
    /// `bricks` is how many the textures have on each axis, and `highest` has the highest level of
    /// each brick. The first time packs everything.
    pub(crate) fn update(
        &mut self,
        tree: &Tree,
        bricks: UVec3,
        highest: &[u8],
        changed: &[usize],
    ) -> Vec<Range<usize>> {
        let is_new = std::mem::take(&mut self.is_new);
        let (stale, flipped) = self.fill(tree, highest, changed);
        let is_stale = |block: usize| is_new || stale[block].levels || stale[block].jumps;
        let count = tree.block_count();
        let filled = Filled {
            tree,
            layers: &self.filled,
        };
        let (blocks, entries) = self.nodes.split_at_mut(count);
        entries
            .par_chunks_exact_mut(CUBE)
            .zip(tree.nodes[count..].par_chunks_exact(CUBE))
            .zip(&self.blocks)
            .enumerate()
            .filter(|(block, _)| is_stale(*block))
            .for_each(|(block, ((entries, numbers), at))| {
                let has_jumps = is_new || stale[block].jumps;
                let around = has_jumps.then(|| filled.around(place(*at, tree.blocks)));
                for (at, (entry, number)) in entries.iter_mut().zip(numbers).enumerate() {
                    let highest = highest_of(*number, highest);
                    if highest > 0 {
                        let at = place(*number as usize - 1, bricks).as_uvec3();
                        *entry = at.x | at.y << 8 | at.z << 16 | u32::from(highest) << HIGHEST;
                    } else if let Some(around) = &around {
                        let at = place(at, UVec3::splat(SIDE as u32)) + SIDE as i32;
                        *entry = around.grow(at.as_uvec3(), BRICK_BITS);
                    }
                }
            });
        let has_flipped = is_new || flipped.contains(&true);
        if has_flipped {
            let all = Counts::new(tree.blocks, |block| filled.has_time(block));
            let flips = Counts::new(tree.blocks, |block| {
                let number = filled.number(block.as_ivec3());
                number.is_some_and(|number| flipped[number])
            });
            blocks
                .par_iter_mut()
                .enumerate()
                .for_each(|(number, node)| {
                    let at = place(number, tree.blocks).as_uvec3();
                    let was_empty = *node & EMPTY != 0;
                    // A box stays the same unless something in it or next to it changed.
                    if filled.has_time(at) {
                        *node = tree.nodes[number];
                    } else if !was_empty || flips.touches(at, *node, BLOCK_BITS) {
                        *node = EMPTY | all.grow(at, BLOCK_BITS);
                    }
                });
        }
        let mut updated = Vec::from_iter(has_flipped.then_some(0..count));
        for block in (0..stale.len()).filter(|block| is_stale(*block)) {
            let start = count + block * CUBE;
            match updated.last_mut() {
                Some(last) if last.end == start => last.end += CUBE,
                _ => updated.push(start..start + CUBE),
            }
        }
        updated
    }

    /// Notes which bricks have time now.
    ///
    /// Returns what that makes stale in each block with bricks, and whether the block itself got its
    /// first time or lost all of it.
    fn fill(&mut self, tree: &Tree, highest: &[u8], changed: &[usize]) -> (Vec<Stale>, Vec<bool>) {
        let mut stale = vec![Stale::default(); self.blocks.len()];
        let mut flipped = vec![false; self.blocks.len()];
        for &number in changed {
            let Some(node) = tree.node(tree.places[number]) else {
                continue;
            };
            let entry = node - tree.block_count();
            let (block, brick) = (entry / CUBE, entry % CUBE);
            stale[block].levels = true;
            let bits = &mut self.filled[block][brick / LAYER];
            let bit = 1 << (brick % LAYER);
            if (*bits & bit != 0) != (highest[number] > 0) {
                *bits ^= bit;
                flipped[block] = true;
            }
        }
        let filled = Filled {
            tree,
            layers: &self.filled,
        };
        for (number, flipped) in self.blocks.iter().zip(&mut flipped) {
            if !*flipped {
                continue;
            }
            let at = place(*number, tree.blocks);
            let near = neighbors().filter_map(|by| filled.number(at + by));
            near.for_each(|near| stale[near].jumps = true);
            let was_empty = self.nodes[*number] & EMPTY != 0;
            *flipped = was_empty == filled.has_time(at.as_uvec3());
        }
        (stale, flipped)
    }
}

/// Returns the highest level of the brick with an entry, which is 0 for a missing one.
fn highest_of(entry: u32, highest: &[u8]) -> u8 {
    match entry {
        0 => 0,
        _ => highest[entry as usize - 1],
    }
}

/// Knows which bricks have any time in them.
struct Filled<'a> {
    tree: &'a Tree,
    /// Is in the order of the blocks that have bricks.
    layers: &'a [Layers],
}

impl Filled<'_> {
    /// Returns which of the blocks with bricks is at a place.
    fn number(&self, place: IVec3) -> Option<usize> {
        let blocks = self.tree.blocks;
        if place.min_element() < 0 || place.as_uvec3().cmpge(blocks).any() {
            return None;
        }
        let start = self.tree.nodes[index(place.as_uvec3(), blocks) as usize] as usize;
        Some(start.checked_sub(self.tree.block_count())? / CUBE)
    }

    /// Returns whether a block has any time in it.
    fn has_time(&self, block: UVec3) -> bool {
        let number = self.number(block.as_ivec3());
        number.is_some_and(|number| self.layers[number] != [0; SIDE])
    }

    /// Counts the bricks with time in a block and the ones around it.
    fn around(&self, block: IVec3) -> Counts {
        let layers = |by| Some(&self.layers[self.number(block + by)?]);
        let near: Vec<Option<&Layers>> = neighbors().map(layers).collect();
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

    /// Returns the nodes of a tree after packing everything.
    fn pack(tree: &Tree, bricks: UVec3, highest: &[u8]) -> Vec<u32> {
        let mut jumps = Jumps::new(tree);
        let all: Vec<usize> = (0..highest.len()).collect();
        let updated = jumps.update(tree, bricks, highest, &all);
        assert_eq!(updated.first(), Some(&(0..tree.nodes.len())));
        jumps.nodes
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
