//! Smooths the time in voxels, so that single ones melt into shapes.

use crate::tree::{CUBE, NEIGHBORS, SIDE};

/// Is the side of a brick with a border of one voxel.
///
/// The border lets the graphics card blend between voxels up to the edge of a brick.
pub const BORDERED: usize = SIDE + 2;
/// Is the farthest that time can spread in voxels, because only direct neighbors are read.
pub const FARTHEST: usize = 6;

/// Is the side of everything that a brick needs to know.
const WIDEST: usize = BORDERED + 2 * FARTHEST;

/// Weighs the voxels on one side of the middle, which comes first.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Weights {
    reach: usize,
    values: [f32; FARTHEST + 1],
}

/// Returns the standard deviation of the curve that smooths over `reach` voxels.
fn deviation(reach: usize) -> f32 {
    // This puts the end of the curve at 2.5 of them, where it is nearly zero.
    (reach.min(FARTHEST) as f32 + 0.5) / 2.5
}

/// Returns how many voxels apart a ray can look at smoothed time without missing anything.
///
/// Nothing in it is narrower than the curve, so more looks would only see the same again.
pub(crate) fn step(reach: usize) -> f32 {
    // This many deviations made no visible difference to many more looks, also at edges.
    const DEVIATIONS: f32 = 1.55;
    // Even without any smoothing, the graphics card blends between voxels.
    const LEAST: f32 = 0.7;
    (deviation(reach) * DEVIATIONS).max(LEAST)
}

impl Weights {
    /// Returns a bell curve that spreads time over `reach` voxels in each direction.
    pub(crate) fn new(reach: usize) -> Self {
        let reach = reach.min(FARTHEST);
        let deviation = deviation(reach);
        let mut values = [0.0; FARTHEST + 1];
        for (index, value) in values[..=reach].iter_mut().enumerate() {
            *value = (-0.5 * (index as f32 / deviation).powi(2)).exp();
        }
        let sum = values[0] + 2.0 * values[1..].iter().sum::<f32>();
        Weights {
            reach,
            values: values.map(|value| value / sum),
        }
    }
}

/// Keeps the memory for smoothing from one brick to the next.
#[derive(Debug)]
pub(crate) struct Smoother {
    /// Has a brick with everything that reaches into it.
    around: Vec<f32>,
    /// Is smoothed along x.
    x: Vec<f32>,
    /// Is smoothed along x and y.
    y: Vec<f32>,
}

impl Default for Smoother {
    fn default() -> Self {
        Smoother {
            around: vec![0.0; WIDEST * WIDEST * WIDEST],
            x: vec![0.0; WIDEST * WIDEST * BORDERED],
            y: vec![0.0; WIDEST * BORDERED * BORDERED],
        }
    }
}

impl Smoother {
    /// Writes the smoothed voxels of a brick and its border.
    ///
    /// `bricks` has the brick in the middle of its 26 neighbors, with nothing for missing ones.
    pub(crate) fn smooth(
        &mut self,
        bricks: &[Option<&[f32; CUBE]>; NEIGHBORS],
        weights: &Weights,
        smoothed: &mut [f32; BORDERED * BORDERED * BORDERED],
    ) {
        let reach = weights.reach;
        let side = BORDERED + 2 * reach;
        self.gather(bricks, 1 + reach, side);
        // Each direction shrinks the box to what is left to smooth.
        for (row, out) in self.around[..side * side * side]
            .chunks_exact(side)
            .zip(self.x.as_chunks_mut::<BORDERED>().0)
        {
            blend(row, 1, weights, out);
        }
        for (plane, out) in self.x[..side * side * BORDERED]
            .chunks_exact(side * BORDERED)
            .zip(self.y.as_chunks_mut::<{ BORDERED * BORDERED }>().0)
        {
            for (y, out) in out.as_chunks_mut::<BORDERED>().0.iter_mut().enumerate() {
                blend(&plane[y * BORDERED..], BORDERED, weights, out);
            }
        }
        let rows = smoothed.as_chunks_mut::<BORDERED>().0.iter_mut();
        for (at, out) in rows.enumerate() {
            blend(&self.y[at * BORDERED..], BORDERED * BORDERED, weights, out);
        }
    }

    /// Copies a brick and `margin` voxels on each side of it.
    fn gather(&mut self, bricks: &[Option<&[f32; CUBE]>; NEIGHBORS], margin: usize, side: usize) {
        for (at, row) in self
            .around
            .chunks_exact_mut(side)
            .take(side * side)
            .enumerate()
        {
            // Starts at the brick before the one in the middle, to stay positive.
            let [y, z] = [at % side, at / side].map(|index| index + SIDE - margin);
            let neighbor = |x: usize| bricks[x + 3 * (y / SIDE + 3 * (z / SIDE))];
            let start = SIDE * (y % SIDE + SIDE * (z % SIDE));
            let (left, rest) = row.split_at_mut(margin);
            let (middle, right) = rest.split_at_mut(SIDE);
            copy(neighbor(0), start + SIDE - margin, left);
            copy(neighbor(1), start, middle);
            copy(neighbor(2), start, right);
        }
    }
}

fn copy(brick: Option<&[f32; CUBE]>, start: usize, row: &mut [f32]) {
    match brick {
        Some(brick) => row.copy_from_slice(&brick[start..start + row.len()]),
        None => row.fill(0.0),
    }
}

/// Writes a row of values that are blended with those before and after them.
///
/// `stride` is how far apart two neighbors are, and the first value of `from` is the first that
/// reaches the row.
fn blend(from: &[f32], stride: usize, weights: &Weights, out: &mut [f32; BORDERED]) {
    let reach = weights.reach;
    let row = |index: usize| from[index * stride..].first_chunk::<BORDERED>();
    let (middle, sides) = (weights.values[0], &weights.values[1..=reach]);
    let Some(values) = row(reach) else { return };
    for (out, value) in out.iter_mut().zip(values) {
        *out = middle * value;
    }
    for (distance, weight) in (1..).zip(sides) {
        let (Some(before), Some(after)) = (row(reach - distance), row(reach + distance)) else {
            return;
        };
        for ((out, before), after) in out.iter_mut().zip(before).zip(after) {
            *out += weight * (before + after);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Is the side of three bricks.
    const ALL: usize = 3 * SIDE;

    /// Returns a value for each voxel in three bricks on each side, with most of them empty.
    fn values() -> Vec<f32> {
        let numbers = (0..ALL * ALL * ALL).map(|i| (i * 7919 % 1009) as f32);
        numbers
            .map(|number| if number > 900.0 { number } else { 0.0 })
            .collect()
    }

    /// Smooths all values one after the other, in the plainest way.
    fn plain(values: &[f32], weights: &Weights, [x, y, z]: [usize; 3]) -> f32 {
        let near = |at: usize| {
            let reach = weights.reach as i32;
            (-reach..=reach)
                .map(move |by| (at as i32 + by, weights.values[by.unsigned_abs() as usize]))
        };
        let mut sum = 0.0;
        for (z, by_z) in near(z) {
            for (y, by_y) in near(y) {
                for (x, by_x) in near(x) {
                    if [x, y, z].iter().all(|at| (0..ALL as i32).contains(at)) {
                        let at = x as usize + ALL * (y as usize + ALL * z as usize);
                        sum += values[at] * by_x * by_y * by_z;
                    }
                }
            }
        }
        sum
    }

    /// Cuts the values into 27 bricks.
    fn cut(values: &[f32]) -> Vec<[f32; CUBE]> {
        (0..27)
            .map(|brick| {
                let corner = [brick % 3, brick / 3 % 3, brick / 9].map(|index| index * SIDE);
                std::array::from_fn(|voxel| {
                    let at = [voxel % SIDE, voxel / SIDE % SIDE, voxel / (SIDE * SIDE)];
                    let [x, y, z] = std::array::from_fn(|axis| corner[axis] + at[axis]);
                    values[x + ALL * (y + ALL * z)]
                })
            })
            .collect()
    }

    #[test]
    fn a_brick_with_its_border_equals_a_plain_blur() {
        let values = values();
        let bricks = cut(&values);
        let around = std::array::from_fn(|index| bricks.get(index));
        let mut smoother = Smoother::default();
        for reach in [0, 1, 3, FARTHEST] {
            let weights = Weights::new(reach);
            let mut smoothed = [0.0; BORDERED * BORDERED * BORDERED];
            smoother.smooth(&around, &weights, &mut smoothed);
            for (index, value) in smoothed.into_iter().enumerate() {
                let at = [
                    index % BORDERED,
                    index / BORDERED % BORDERED,
                    index / (BORDERED * BORDERED),
                ];
                // The border starts one voxel before the brick in the middle.
                let expected = plain(&values, &weights, at.map(|index| index + SIDE - 1));
                assert!(
                    (value - expected).abs() < 0.01,
                    "{value} is not {expected} at {at:?}"
                );
            }
        }
    }

    #[test]
    fn smoothing_keeps_the_time() {
        let mut middle = [0.0; CUBE];
        middle[7 + SIDE * (7 + SIDE * 7)] = 10.0;
        middle[0] = 5.0;
        for reach in 0..=FARTHEST {
            let weights = Weights::new(reach);
            let mut smoother = Smoother::default();
            let mut sum = 0.0;
            // The time spreads into all neighbors, so each of them is smoothed as well.
            for brick in 0..27 {
                let place = [brick % 3, brick / 3 % 3, brick / 9];
                let mut around = [None; NEIGHBORS];
                around[2 - place[0] + 3 * (2 - place[1] + 3 * (2 - place[2]))] = Some(&middle);
                let mut smoothed = [0.0; BORDERED * BORDERED * BORDERED];
                smoother.smooth(&around, &weights, &mut smoothed);
                sum += smoothed
                    .iter()
                    .enumerate()
                    .filter(|(index, _)| {
                        let at = [
                            index % BORDERED,
                            index / BORDERED % BORDERED,
                            index / (BORDERED * BORDERED),
                        ];
                        at.iter().all(|index| (1..=SIDE).contains(index))
                    })
                    .map(|(_, value)| value)
                    .sum::<f32>();
            }
            assert!((sum - 15.0).abs() < 1e-3, "{sum} for a reach of {reach}");
        }
    }

    #[test]
    fn missing_bricks_are_empty() {
        let mut smoothed = [1.0; BORDERED * BORDERED * BORDERED];
        Smoother::default().smooth(&[None; NEIGHBORS], &Weights::new(3), &mut smoothed);
        assert!(smoothed.iter().all(|value| *value == 0.0));
    }
}
