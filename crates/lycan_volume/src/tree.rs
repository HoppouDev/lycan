//! Finds bricks by their place.
//!
//! A brick has 8 voxels on each side, and only exists where someone was, or close to that.
//! Nearly all of a map is empty, so a block of 8 bricks on each side that has none takes a single
//! number, which also lets rays jump across it.

use glam::{IVec3, UVec3, ivec3};
use rayon::prelude::*;

use crate::smooth::FARTHEST;

/// Is the side of a brick in voxels, and of a block in bricks.
pub(crate) const SIDE: usize = 8;
/// Is the number of voxels in a brick, and of bricks in a block.
pub(crate) const CUBE: usize = SIDE * SIDE * SIDE;

/// Is the number of bricks around a brick, and the brick itself.
pub(crate) const NEIGHBORS: usize = 27;

/// Has the bricks of a volume in order, and where each of them is.
#[derive(Debug)]
pub(crate) struct Tree {
    /// Is how many blocks there are on each axis.
    pub(crate) blocks: UVec3,
    /// Has a number for each block, which is 0 without bricks, or where its bricks are in here.
    ///
    /// Those are 0 for a missing brick, or the brick's number plus 1.
    pub(crate) nodes: Vec<u32>,
    /// Has the place of each brick, counted in bricks from the lowest corner.
    pub(crate) places: Vec<IVec3>,
}

impl Tree {
    /// Creates the bricks that smoothing can spread time to.
    ///
    /// `visited` has the lowest and the highest voxel with any time in it, for each brick that has
    /// some. What would be outside of the volume is left out.
    pub(crate) fn new(blocks: UVec3, visited: &[[IVec3; 2]]) -> Self {
        let count = blocks.element_product() as usize;
        let mut keys: Vec<u32> = visited
            .par_iter()
            .flat_map_iter(|[low, high]| {
                let low = (low - FARTHEST as i32) >> SIDE.ilog2();
                let size = ((high + FARTHEST as i32) >> SIDE.ilog2()) - low + 1;
                let bricks = (0..size.element_product() as usize)
                    .map(move |number| low + place(number, size.as_uvec3()));
                bricks.filter_map(|brick| key(blocks, brick))
            })
            .collect();
        keys.par_sort_unstable();
        keys.dedup();

        let mut nodes = vec![0; count];
        let mut places = Vec::with_capacity(keys.len());
        for (number, key) in (1..).zip(keys) {
            let (block, brick) = (key as usize / CUBE, key as usize % CUBE);
            if nodes[block] == 0 {
                nodes[block] = nodes.len() as u32;
                nodes.resize(nodes.len() + CUBE, 0);
            }
            let start = nodes[block] as usize;
            nodes[start + brick] = number;
            places
                .push(place(block, blocks) * SIDE as i32 + place(brick, UVec3::splat(SIDE as u32)));
        }
        Tree {
            blocks,
            nodes,
            places,
        }
    }

    /// Returns how many blocks there are, whose numbers come before those of bricks.
    pub(crate) fn block_count(&self) -> usize {
        self.blocks.element_product() as usize
    }

    /// Returns which node is about the brick at a place, if there are any bricks in its block.
    pub(crate) fn node(&self, place: IVec3) -> Option<usize> {
        let key = key(self.blocks, place)? as usize;
        match self.nodes[key / CUBE] {
            0 => None,
            start => Some(start as usize + key % CUBE),
        }
    }

    /// Returns the number of the brick at a place, if there is one.
    pub(crate) fn find(&self, place: IVec3) -> Option<usize> {
        (self.nodes[self.node(place)?] as usize).checked_sub(1)
    }

    /// Returns the numbers of the bricks around a brick, which is in the middle itself.
    pub(crate) fn around(&self, number: usize) -> [Option<usize>; NEIGHBORS] {
        let mut around = [None; NEIGHBORS];
        for (near, by) in around.iter_mut().zip(neighbors()) {
            *near = self.find(self.places[number] + by);
        }
        around
    }
}

/// Returns the way to each of the 26 neighbors, and to the brick itself in the middle.
pub(crate) fn neighbors() -> impl Iterator<Item = IVec3> {
    (0..NEIGHBORS as i32).map(|index| ivec3(index % 3, index / 3 % 3, index / 9) - 1)
}

/// Returns the block and then the brick in it as one number, unless the place is outside.
fn key(blocks: UVec3, place: IVec3) -> Option<u32> {
    let block = place.div_euclid(IVec3::splat(SIDE as i32));
    if place.min_element() < 0 || block.as_uvec3().cmpge(blocks).any() {
        return None;
    }
    let brick = place.rem_euclid(IVec3::splat(SIDE as i32)).as_uvec3();
    let block = index(block.as_uvec3(), blocks);
    Some(block * CUBE as u32 + index(brick, UVec3::splat(SIDE as u32)))
}

/// Returns the number of a place in a box, with x running fastest.
pub(crate) fn index(place: UVec3, size: UVec3) -> u32 {
    place.x + size.x * (place.y + size.y * place.z)
}

/// Returns the place in a box that a number stands for, with x running fastest.
#[must_use]
pub fn place(index: usize, size: UVec3) -> IVec3 {
    let (x, y) = (size.x as usize, size.y as usize);
    ivec3(
        (index % x) as i32,
        (index / x % y) as i32,
        (index / (x * y)) as i32,
    )
}

#[cfg(test)]
mod tests {
    use glam::uvec3;

    use super::*;

    #[test]
    fn bricks_exist_where_time_can_spread_to() {
        // The first one is in a corner of its brick, and the second one fills all of it.
        let visited = [
            [IVec3::splat(80); 2],
            [ivec3(0, 120, 56), ivec3(7, 127, 63)],
        ];
        let tree = Tree::new(uvec3(2, 3, 2), &visited);
        // The second brick is at a wall, so a third of its neighbors would be outside.
        assert_eq!(tree.places.len(), 8 + 18);
        for (number, place) in tree.places.iter().enumerate() {
            assert_eq!(tree.find(*place), Some(number));
        }
        for place in [ivec3(9, 9, 9), ivec3(10, 10, 10), ivec3(1, 16, 8)] {
            assert!(tree.find(place).is_some(), "{place}");
        }
        for place in [
            ivec3(11, 10, 10),
            ivec3(-1, 15, 7),
            ivec3(0, 24, 0),
            IVec3::MAX,
        ] {
            assert_eq!(tree.find(place), None, "{place}");
        }
    }

    #[test]
    fn an_index_leads_back_to_its_place() {
        let size = uvec3(3, 4, 5);
        for number in 0..60 {
            assert_eq!(index(place(number, size).as_uvec3(), size), number as u32);
        }
    }

    #[test]
    fn nothing_visited_gives_no_bricks() {
        let tree = Tree::new(uvec3(2, 2, 2), &[]);
        assert!(tree.places.is_empty());
        assert_eq!(tree.nodes, [0; 8]);
        assert_eq!(tree.find(IVec3::ZERO), None);
    }
}
