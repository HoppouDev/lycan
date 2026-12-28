//! Finds the part of a map that people share.
//!
//! Someone always leaves a map and flies far away, which would make everything else tiny.

/// Is the side of a block in game units, about 20 meters, which people share within seconds.
pub const BLOCK: f32 = 800.0;

/// Is how many people it takes before the blocks they share tell the shape of a map.
const CROWD: usize = 10;
/// Is the share of those who left again that has to know a block, or it is out of bounds.
///
/// Over hours, even far away places get a few visitors, and sometimes a group flies there.
const KNOWN: f32 = 0.12;
/// Is the share left out on each side, because even strays can cross the way of someone.
const STRAY: f32 = 0.01;

/// Returns the lowest and the highest block that people share.
///
/// A few people share nothing, because they spread out too much to meet everywhere.
/// `visitors` counts the people who were in each block, `everyone` those who were on the map, and
/// `online` those who still are. They may have come a moment ago, and only those who left again had the
/// time to go everywhere.
pub fn shared(
    visitors: impl IntoIterator<Item = ([i32; 2], usize)>,
    everyone: usize,
    online: usize,
) -> Option<[[i32; 2]; 2]> {
    if everyone < CROWD {
        return None;
    }
    let left = everyone.saturating_sub(online);
    let enough = ((left as f32 * KNOWN) as usize).max(2);
    let visitors = visitors.into_iter();
    let known = visitors.filter(|(_, people)| *people >= enough);
    span(&known.map(|(block, _)| block).collect::<Vec<_>>())
}

/// Returns the lowest and the highest place on each axis, without a few strays on both ends.
pub fn span<const N: usize>(places: &[[i32; N]]) -> Option<[[i32; N]; 2]> {
    let last = places.len().checked_sub(1)?;
    let stray = (places.len() as f32 * STRAY) as usize;
    let mut corners = [[0; N]; 2];
    let mut values = Vec::with_capacity(places.len());
    for axis in 0..N {
        values.clear();
        values.extend(places.iter().map(|place| place[axis]));
        values.sort_unstable();
        corners[0][axis] = values[stray];
        corners[1][axis] = values[last - stray];
    }
    Some(corners)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_group_out_of_bounds_does_not_stretch_a_map_that_many_know() {
        let visitors = [([0, 0], 100), ([1, 0], 60), ([900, 900], 5)];
        assert_eq!(shared(visitors, 100, 50), Some([[0, 0], [1, 0]]));
        // While everyone is still here, two people are enough to know a place.
        assert_eq!(shared(visitors, 100, 100), Some([[0, 0], [900, 900]]));
    }

    #[test]
    fn a_few_people_or_strangers_share_nothing() {
        assert_eq!(shared([([0, 0], 9)], 9, 9), None);
        assert_eq!(shared([([0, 0], 1), ([1, 1], 1)], 20, 20), None);
    }

    #[test]
    fn a_span_leaves_out_one_percent_on_each_end() {
        let mut places: Vec<[i32; 3]> = (0..200).map(|i| [i, -i, 7]).collect();
        assert_eq!(span(&places), Some([[2, -197, 7], [197, -2, 7]]));
        places.truncate(1);
        assert_eq!(span(&places), Some([[0, 0, 7]; 2]));
        assert_eq!(span::<3>(&[]), None);
    }
}
