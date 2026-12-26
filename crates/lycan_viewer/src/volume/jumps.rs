//! Packs the tree of bricks for the shader, with how far a ray can jump from each empty place.

use bevy::math::{IVec3, UVec3};
use rayon::prelude::*;

use super::tree::{CUBE, SIDE, Tree, index, neighbors, place};

/// Marks a block without any time in it. The other bits have its distance to one that has some.
const EMPTY: u32 = 1 << 31;
/// Is where the highest level of a brick starts, after 8 bits for its place on each axis.
const HIGHEST: u32 = 24;
/// Is the side of a block together with the ones around it, in bricks.
const WINDOW: usize = 3 * SIDE;

/// Has a bit for each brick with time in a block, in one number for each layer.
type Filled = [u64; SIDE];

/// Returns the nodes of a tree as the shader needs them.
///
/// `bricks` is how many the textures have on each axis, and `highest` has the highest level of each
/// brick. A brick becomes its place in the textures with its highest level. One without any time
/// becomes the distance to the next one that has some, in bricks. A block does so in blocks.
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
            let far = gaps(place(*block, tree.blocks), find);
            for (entry, far) in entries.iter_mut().zip(far) {
                *entry = match highest_of(*entry) {
                    0 => far,
                    highest => {
                        let at = place(*entry as usize - 1, bricks).as_uvec3();
                        at.x | at.y << 8 | at.z << 16 | u32::from(highest) << HIGHEST
                    }
                };
            }
        });
    let is_filled = |place| find(place).is_some_and(|layers| layers.iter().any(|bits| *bits != 0));
    for (node, far) in blocks.iter_mut().zip(block_gaps(tree.blocks, is_filled)) {
        if far > 0 {
            *node = EMPTY | far;
        }
    }
    nodes
}

/// Returns how far each brick of a block is away from the next one with time, along the axis where
/// that is the farthest. This is at least 1, and at most the side of a block.
fn gaps<'a>(block: IVec3, find: impl Fn(IVec3) -> Option<&'a Filled>) -> [u32; CUBE] {
    // Each row of bricks is a number, so that they widen together.
    let mut rows = [[0_u32; WINDOW]; WINDOW];
    for by in neighbors() {
        let Some(layers) = find(block + by) else {
            continue;
        };
        let [x, y, z] = (by + 1).to_array().map(|by| by as usize * SIDE);
        for (layer, rows) in layers.iter().zip(&mut rows[z..]) {
            for (row, bits) in rows[y..].iter_mut().zip(layer.to_le_bytes()) {
                *row |= u32::from(bits) << x;
            }
        }
    }
    let mut far = [1; CUBE];
    for _ in 1..SIDE {
        rows = widen(&rows);
        for (number, far) in far.iter_mut().enumerate() {
            let (x, y, z) = (number % SIDE, number / SIDE % SIDE, number / (SIDE * SIDE));
            *far += !(rows[SIDE + z][SIDE + y] >> (SIDE + x)) & 1;
        }
    }
    far
}

/// Lets each brick fill all bricks around it.
fn widen(rows: &[[u32; WINDOW]; WINDOW]) -> [[u32; WINDOW]; WINDOW] {
    let around = |at: usize| [at.saturating_sub(1), at, (at + 1).min(WINDOW - 1)];
    let wide = rows.map(|layer| {
        let layer = layer.map(|row| row | row << 1 | row >> 1);
        std::array::from_fn(|y| around(y).iter().fold(0, |row, y| row | layer[*y]))
    });
    std::array::from_fn(|z| {
        let layers = around(z).map(|z: usize| -> [u32; WINDOW] { wide[z] });
        std::array::from_fn(|y| layers[0][y] | layers[1][y] | layers[2][y])
    })
}

/// Returns how far each block is away from the next one with time, along the axis where that is the
/// farthest.
fn block_gaps(blocks: UVec3, is_filled: impl Fn(IVec3) -> bool) -> Vec<u32> {
    // Without any time, a ray jumps out of the volume at once.
    let most = blocks.max_element();
    let count = blocks.element_product() as usize;
    let mut far: Vec<u32> = (0..count)
        .map(|block| {
            if is_filled(place(block, blocks)) {
                0
            } else {
                most
            }
        })
        .collect();
    let around: Vec<IVec3> = neighbors().collect();
    let mut spread = |block: usize, from: &[IVec3]| {
        let at = place(block, blocks);
        for by in from {
            let near = at + by;
            if near.min_element() >= 0 && near.as_uvec3().cmplt(blocks).all() {
                far[block] = far[block].min(far[index(near.as_uvec3(), blocks) as usize] + 1);
            }
        }
    };
    // Going once in each direction finds every way, because each pass knows all blocks before it.
    (0..count).for_each(|block| spread(block, &around[..13]));
    (0..count)
        .rev()
        .for_each(|block| spread(block, &around[14..]));
    far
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

    #[test]
    fn a_jump_goes_exactly_to_the_next_brick_with_time() {
        let (tree, highest) = tree();
        let nodes = pack(&tree, BRICKS, &highest);
        let filled: Vec<IVec3> = tree
            .places
            .iter()
            .zip(&highest)
            .filter_map(|(at, highest)| (*highest > 0).then_some(*at))
            .collect();
        let nearest = |at: IVec3, side: i32| {
            let far = |other: &IVec3| (other / side - at).abs().max_element() as u32;
            filled.iter().map(far).min().unwrap()
        };
        let bricks = BLOCKS * 8;
        let (mut in_blocks, mut in_bricks) = (0, 0);
        for at in (0..bricks.element_product() as usize).map(|number| place(number, bricks)) {
            let node = nodes[index(at.as_uvec3() / 8, BLOCKS) as usize];
            if node & EMPTY != 0 {
                assert_eq!(node & !EMPTY, nearest(at / 8, 8), "block at {at}");
                in_blocks += 1;
                continue;
            }
            let entry = nodes[(node + index(at.as_uvec3() % 8, UVec3::splat(8))) as usize];
            if entry >> HIGHEST == 0 {
                assert_eq!(entry, nearest(at, 1).min(8), "brick at {at}");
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
        assert!(blocks.iter().all(|node| *node == EMPTY | 5));
    }
}
