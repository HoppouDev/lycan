//! Counts what is filled in a box, and finds how far an empty one reaches.

use glam::UVec3;

use crate::tree::index;

/// Knows how much of any box is filled.
pub(crate) struct Counts {
    size: UVec3,
    /// Has the number of filled places before each corner on all axes.
    before: Vec<u32>,
}

impl Counts {
    /// Counts the places of a box that are filled.
    pub(crate) fn new(size: UVec3, is_filled: impl Fn(UVec3) -> bool) -> Self {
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

    /// Returns whether anything is filled in a box that [`Counts::grow`] found, or right next to it.
    pub(crate) fn touches(&self, at: UVec3, packed: u32, bits: u32) -> bool {
        let reach = |first: u32| {
            let part = |axis: u32| packed >> ((first + axis) * bits) & ((1 << bits) - 1);
            UVec3::new(part(0), part(1), part(2)) + 1
        };
        let high = (at + reach(3) + 1).min(self.size);
        !self.is_empty(at.saturating_sub(reach(0)), high)
    }

    /// Returns how far an empty box around a place reaches, with this many bits for each direction.
    ///
    /// The three directions to lower places come first. A box can be flat, so rays that go along
    /// the ground jump far although they are close to it.
    pub(crate) fn grow(&self, at: UVec3, bits: u32) -> u32 {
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
