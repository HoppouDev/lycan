//! Finds the part of a map to build voxels for.

use std::collections::HashSet;

use glam::{IVec3, Vec3, ivec3};
use lycan_recording::area::{BLOCK, shared, span};
use lycan_recording::format::Capture;
use lycan_recording::steps::{parts, steps};
use lycan_recording::{METERS, MapId, PlayerId, Recording};
use rayon::prelude::*;

/// Is the share of everyone who has to have been in a cube of 1 m.
///
/// This removes the flights above a map.
const KNOWN: f32 = 0.015;
/// Is the largest size in meters, because few people can spread over an endless map.
const LARGEST: IVec3 = ivec3(1024, 256, 1024);

/// Keeps cubes positive in a key, and reaches 32 km in each direction.
const MIDDLE: i32 = 1 << 15;
/// Is the number of bits for a person in a key, and for a cube on each axis.
const BITS: u32 = 16;

/// Holds the cubes of 1 m that count as a part of the map.
#[derive(Debug, PartialEq)]
pub struct Area {
    /// Is the lowest corner in meters.
    pub(crate) low: IVec3,
    /// Is the highest corner in meters.
    pub(crate) high: IVec3,
    cubes: HashSet<IVec3>,
}

impl Area {
    /// Finds the area of a map, or nothing when nobody was there.
    pub fn find(recording: &Recording, map: MapId) -> Option<Self> {
        let mut cubes = visits(recording, map, |place| place.floor().as_ivec3());
        let mut blocks = visits(recording, map, |place| {
            (place / METERS / BLOCK).floor().as_ivec3().with_y(0)
        });
        let everyone = people(&blocks);
        let blocks = count(&mut blocks);
        let visitors = blocks.map(|(block, people)| ([block.x, block.z], people));
        let blocks = shared(visitors, everyone, online(recording, map));
        let enough = blocks.map_or(1.0, |_| everyone as f32 * KNOWN);
        // Blocks have no height, so every height is in them.
        let [low, high] = blocks.map_or([IVec3::MIN, IVec3::MAX], |[low, high]| {
            let corner = |[x, z]: [i32; 2], y| {
                let corner = IVec3::new(x, 0, z).as_vec3() * BLOCK * METERS;
                corner.round().as_ivec3().with_y(y)
            };
            [
                corner(low, i32::MIN),
                corner(high.map(|index| index + 1), i32::MAX),
            ]
        });
        let is_known = |cube: IVec3, people: usize| {
            people as f32 >= enough && cube.cmpge(low).all() && cube.cmplt(high).all()
        };
        let known = count(&mut cubes).filter(|(cube, people)| is_known(*cube, *people));
        let known: Vec<IVec3> = known.map(|(cube, _)| cube).collect();
        Area::around(&known)
    }

    /// Returns the area with these cubes, without the farthest ones when they are too far apart.
    fn around(cubes: &[IVec3]) -> Option<Self> {
        let mut low = cubes.iter().copied().reduce(IVec3::min)?;
        let mut high = cubes.iter().copied().reduce(IVec3::max)? + 1;
        if (high - low).cmpgt(LARGEST).any() {
            let places: Vec<[i32; 3]> = cubes.iter().map(IVec3::to_array).collect();
            let [least, most] = span(&places)?.map(IVec3::from_array);
            let middle = (least + most) / 2;
            low = low.max(middle - LARGEST / 2);
            high = high.min(middle + LARGEST / 2);
        }
        let is_inside = |cube: &&IVec3| cube.cmpge(low).all() && cube.cmplt(high).all();
        Some(Area {
            low,
            high,
            cubes: cubes.iter().filter(is_inside).copied().collect(),
        })
    }

    /// Returns the middle of each cube in meters.
    pub fn places(&self) -> impl Iterator<Item = Vec3> {
        self.cubes.iter().map(|cube| cube.as_vec3() + 0.5)
    }

    /// Returns the lowest corner of each cube in meters.
    pub(crate) fn cubes(&self) -> impl Iterator<Item = IVec3> {
        self.cubes.iter().copied()
    }

    /// Returns whether the cube around a place in meters counts.
    pub(crate) fn contains(&self, place: Vec3) -> bool {
        self.cubes.contains(&place.floor().as_ivec3())
    }
}

/// Returns a key for each person in each place, where `locate` turns meters into the place.
fn visits(recording: &Recording, map: MapId, locate: impl Fn(Vec3) -> IVec3 + Sync) -> Vec<u64> {
    let mut visits: Vec<u64> = parts(recording)
        .into_par_iter()
        .flat_map_iter(|part| {
            let mut visits = Vec::new();
            let mut last = vec![IVec3::MAX; recording.names().len()];
            steps(recording, map, part, |step| {
                for piece in step.pieces(1.0) {
                    let place = locate(piece.middle);
                    let last = &mut last[step.player.index()];
                    if *last != place {
                        *last = place;
                        visits.push(key(place, step.player));
                    }
                }
            });
            visits
        })
        .collect();
    visits.par_sort_unstable();
    visits.dedup();
    visits
}

fn key(place: IVec3, player: PlayerId) -> u64 {
    let place = (place + MIDDLE).clamp(IVec3::ZERO, IVec3::splat(2 * MIDDLE - 1));
    let [x, y, z] = place.to_array().map(|axis| axis as u64);
    ((x << BITS | y) << BITS | z) << BITS | player.index() as u64
}

/// Returns each place with how many people were there.
fn count(visits: &mut [u64]) -> impl Iterator<Item = (IVec3, usize)> {
    visits
        .chunk_by(|a, b| a >> BITS == b >> BITS)
        .map(|visitors| {
            let axis = |index: u32| (visitors[0] >> (BITS * index)) as i32 & (2 * MIDDLE - 1);
            (ivec3(axis(3), axis(2), axis(1)) - MIDDLE, visitors.len())
        })
}

/// Counts the different people in these visits.
fn people(visits: &[u64]) -> usize {
    let players = visits.iter().map(|visit| *visit as u16);
    players.collect::<HashSet<_>>().len()
}

/// Returns how many people were usually on a map at the same time.
fn online(recording: &Recording, map: MapId) -> usize {
    let captures = (0..recording.len()).map(|index| recording.capture(index).0);
    let here = captures.filter(|capture| capture.map() == map);
    let mut players: Vec<u32> = here.map(Capture::players).collect();
    if players.is_empty() {
        return 0;
    }
    let middle = players.len() / 2;
    *players.select_nth_unstable(middle).1 as usize
}

#[cfg(test)]
mod tests {
    use glam::vec3;

    use lycan_recording::samples::recording;

    use super::*;

    /// Returns the area of a map where every player is at one place for a second.
    fn find(places: &[Vec3]) -> Option<Area> {
        let players: Vec<_> = (0..).zip(places.iter().copied()).collect();
        Area::find(
            &recording(&[(0, 0, &players), (900, 0, &players)]),
            MapId::default(),
        )
    }

    #[test]
    fn a_crowd_decides_what_belongs_to_the_map() {
        let mut places = vec![vec3(5.5, 1.5, -3.5); 12];
        places.extend([vec3(9.5, 1.5, -3.5); 2]);
        places.push(vec3(3000.0, 900.0, 0.0));
        let area = find(&places).unwrap();
        assert!(area.contains(places[0]) && area.contains(places[12]));
        assert!(!area.contains(places[14]), "someone is alone there");
        assert_eq!((area.low, area.high), (ivec3(5, 1, -4), ivec3(10, 2, -3)));
    }

    #[test]
    fn everywhere_counts_for_a_few_people() {
        let places = [vec3(0.5, 0.5, 0.5), vec3(-99.5, 40.5, 0.5)];
        let area = find(&places).unwrap();
        assert!(places.into_iter().all(|place| area.contains(place)));
        let mut middles: Vec<Vec3> = area.places().collect();
        middles.sort_by(|a, b| b.x.total_cmp(&a.x));
        assert_eq!(middles, places);
        assert!(find(&[]).is_none());
    }

    #[test]
    fn an_endless_map_is_cut_around_most_places() {
        let mut places = vec![Vec3::splat(0.5); 1];
        places.extend((0..8).map(|i| vec3(i as f32 * 30.0 + 0.5, 0.5, 0.5)));
        places.push(vec3(9000.5, 0.5, 0.5));
        // Nine people are too few for a crowd, and the tenth place is the one of someone far away.
        let area = find(&places[1..]).unwrap();
        let size = area.high - area.low;
        assert!(size.cmple(LARGEST).all(), "{size}");
    }
}
