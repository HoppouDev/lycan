//! Carries shells and swings of the map to where they are at the shown moment.

use std::f32::consts::FRAC_PI_2;
use std::time::Duration;

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use lycan_recording::PlayerId;
use lycan_recording::turn::upright;
use lycan_render::{Object, Objects};

use super::wake::{on_map, turn_on_map};
use crate::camera::Stir;
use crate::playback::{Playback, Someone, everyone_upright};
use crate::recording::{Opened, Something};

/// Starts the names of the seats of swings in recordings.
const SEAT: &str = "SwingSeat ";
/// Ends the names of what the picture of such a seat is in on the map, which has no seats themselves.
const WITHIN: &str = "/SwingSeat";
/// Is how far apart a seat and its picture can be, which turn around the same place.
const NEAR: f32 = 1.0;

/// Is how far below the hinge of a swing people are who sit on it, and how much that differs, in inches.
const BELOW: [f32; 2] = [102.6, 12.0];
/// Is how far beside the middle of a seat they can be, in inches.
const BESIDE: f32 = 15.0;
/// Is for how long somebody has to be there until they count.
const SEATED: Duration = Duration::from_millis(500);
/// Is how long an empty swing takes to hang down again.
const CALM: Duration = Duration::from_secs(1);
/// Is the time between two looks at who sat on a swing.
const STEP: Duration = Duration::from_millis(50);

/// Knows the swings of the map, and who sits on them as far as nothing tells it.
#[derive(Debug, Default, Resource)]
pub(crate) struct Swings {
    /// Are the objects that are pictures of seats, with how they hang while nobody swings.
    seats: Vec<(usize, Transform)>,
    /// Has how those who sit on them are turned, with y up.
    riders: Vec<(PlayerId, Quat)>,
    /// Are the objects with an id in the game, because there are too many to search all of them in each frame.
    ids: HashMap<u32, Vec<usize>>,
}

impl Swings {
    /// Returns how someone is turned if they seem to sit on a swing.
    pub(super) fn turn(&self, player: PlayerId) -> Option<Quat> {
        let rider = self.riders.iter().find(|(rider, _)| *rider == player);
        rider.map(|(_, turn)| *turn)
    }

    /// Returns whether someone seems to sit on a swing at a moment, where `find` returns where they are then.
    pub(super) fn is_used(
        &self,
        moment: Duration,
        find: impl Fn(Duration) -> Option<Vec3>,
    ) -> bool {
        self.seats.iter().any(|(_, seat)| {
            let is_there = |moment| find(moment).is_some_and(|at| angle(seat, at).is_some());
            is_there(moment) && is_there(moment.saturating_sub(SEATED))
        })
    }
}

/// Puts all shells and swings where they are.
pub(crate) fn carry(
    playback: Res<Playback>,
    opened: Option<Res<Opened>>,
    mut objects: ResMut<Objects>,
    mut swings: ResMut<Swings>,
    mut stir: ResMut<Stir>,
    mut last: Local<Vec<(usize, Vec3, Quat)>>,
) {
    let Swings { seats, riders, ids } = &mut *swings;
    if objects.is_changed() {
        *seats = self::seats(objects.all());
        *ids = self::ids(objects.all());
    }
    riders.clear();
    let mut places = Vec::new();
    if let Some(opened) = opened.filter(|_| !objects.all().is_empty()) {
        let motions = opened.motions();
        let now = opened.begin.since_epoch() + playback.moment;
        let mut has_seats = false;
        for thing in motions.things.at(now) {
            has_seats |= thing.name.starts_with(SEAT);
            places.extend(linked(objects.all(), ids, seats, &thing));
        }
        if !has_seats {
            let look = |moment| everyone_upright(&opened, moment);
            for swung in swing(seats.clone(), playback.moment, look) {
                places.push((swung.seat, swung.place, swung.turn));
                // Whoever sits on a swing faces where it does, and turns over with it.
                let rider = swung.rider.filter(|rider| !motions.knows(*rider));
                riders.extend(rider.map(|rider| (rider, upright(swung.turn))));
            }
        }
    }
    if *last != places {
        stir.0 = true;
        last.clone_from(&places);
    }
    // Everybody else only waits for changes that somebody makes.
    objects.bypass_change_detection().carry(places);
}

/// Returns the object of the map that a recorded thing is, with its place and turn in inches with z up.
fn linked(
    objects: &[Object],
    ids: &HashMap<u32, Vec<usize>>,
    seats: &[(usize, Transform)],
    thing: &Something,
) -> Option<(usize, Vec3, Quat)> {
    let (kind, number) = thing.name.rsplit_once(' ')?;
    let (place, turn) = (on_map(thing.place), turn_on_map(thing.turn));
    if thing.name.starts_with(SEAT) {
        // The picture hangs in the seat, which lies on its back.
        let turn = turn * Quat::from_rotation_x(FRAC_PI_2);
        let mut seats = seats.iter();
        let (object, _) = seats.find(|(_, seat)| seat.translation.distance(place) < NEAR)?;
        return Some((*object, place, turn));
    }
    let number = u32::from_str_radix(number, 16).ok()?;
    let mut same = ids.get(&number)?.iter();
    let object = same.find(|object| objects[**object].known.name == kind)?;
    Some((*object, place, turn))
}

/// Returns the objects with the first part of their id, by which recordings name them.
fn ids(objects: &[Object]) -> HashMap<u32, Vec<usize>> {
    let mut all: HashMap<u32, Vec<usize>> = HashMap::default();
    for (number, object) in objects.iter().enumerate() {
        let id = object.known.ids.as_ref().map(|ids| ids.object);
        if let Some(id) = id.and_then(|id| id.first_chunk().copied()) {
            all.entry(u32::from_le_bytes(id)).or_default().push(number);
        }
    }
    all
}

/// Returns the pictures of all seats of swings, which hang on their own place.
fn seats(objects: &[Object]) -> Vec<(usize, Transform)> {
    let seats = objects.iter().enumerate();
    let seats =
        seats.filter(|(_, object)| object.is_drawn() && object.known.within.ends_with(WITHIN));
    seats
        .map(|(number, object)| (number, object.original()))
        .collect()
}

/// Is a swing that hangs as someone pulls it, in inches with z up.
#[derive(Clone, Copy, Debug)]
struct Swung {
    seat: usize,
    place: Vec3,
    turn: Quat,
    /// Is whoever sits on it at this moment.
    rider: Option<PlayerId>,
}

/// Returns how the seats of swings hang below people who sit on them, where `look` returns everyone at a moment.
// Shortcut: a swing that nobody sits on hangs still, record its seat to see it swing out.
fn swing(
    mut seats: Vec<(usize, Transform)>,
    moment: Duration,
    look: impl Fn(Duration) -> Vec<Someone>,
) -> Vec<Swung> {
    let mut swings = Vec::new();
    let mut passed = Duration::ZERO;
    while !seats.is_empty() && passed < CALM {
        let Some(moment) = moment.checked_sub(passed) else {
            break;
        };
        let (people, before) = (look(moment), look(moment.saturating_sub(SEATED)));
        let left = 1.0 - passed.div_duration_f32(CALM);
        seats.retain(|(object, seat)| {
            let found = people.iter().find_map(|someone| {
                let was_there = before.iter().any(|before| {
                    before.player == someone.player && angle(seat, before.place).is_some()
                });
                let angle = angle(seat, someone.place).filter(|_| was_there)?;
                Some((someone.player, angle))
            });
            if let Some((player, angle)) = found {
                swings.push(Swung {
                    seat: *object,
                    place: seat.translation,
                    turn: seat.rotation * Quat::from_rotation_y(angle * left),
                    rider: passed.is_zero().then_some(player),
                });
            }
            found.is_none()
        });
        passed += STEP;
    }
    swings
}

/// Returns how far a seat swings out in radians if somebody at this place sits on it.
fn angle(seat: &Transform, place: Vec3) -> Option<f32> {
    let seen = seat.rotation.inverse() * (on_map(place) - seat.translation);
    let is_near = (seen.xz().length() - BELOW[0]).abs() < BELOW[1] && seen.y.abs() < BESIDE;
    is_near.then(|| (-seen.x).atan2(-seen.z))
}

#[cfg(test)]
mod tests {
    use bevy::math::Affine3A;
    use lycan_recording::place;

    use super::*;

    /// Is the picture of a seat, as the map of the game has it.
    fn seat() -> (usize, Transform) {
        let turn = Quat::from_xyzw(0.0, 0.0, 0.629_891_3, 0.776_683_4);
        let hinge = Transform::from_xyz(-3424.462, -1635.528, 1741.948);
        (7, hinge.with_rotation(turn))
    }

    #[test]
    fn a_thing_is_linked_by_its_name_and_id() {
        let object = |name: &str, number: u32| {
            let mut object = [0; 16];
            object[..4].copy_from_slice(&number.to_le_bytes());
            lycan_map::Object {
                name: name.to_owned(),
                within: String::new(),
                parent: None,
                place: Vec3::ZERO,
                turn: Quat::IDENTITY,
                scale: Vec3::ONE,
                obstacles: Vec::new(),
                ids: Some(lycan_map::Ids {
                    object,
                    local: Affine3A::IDENTITY,
                    models: Vec::new(),
                    colliders: Vec::new(),
                    landscape: None,
                }),
            }
        };
        let objects = Objects::new(vec![
            object("shell_1", 1),
            object("rock", 0x8c9b_7e41),
            object("shell_1", 0x8c9b_7e41),
        ]);
        let find = |name: &str, at: Vec3, turn: Quat| {
            let thing = Something {
                name: name.into(),
                place: place(at),
                turn: upright(turn),
            };
            linked(objects.all(), &ids(objects.all()), &[seat()], &thing)
        };
        let turn = Quat::from_rotation_x(1.0);
        let (object, at, turned) = find("shell_1 8c9b7e41", Vec3::X, turn).unwrap();
        assert_eq!(object, 2);
        assert!(at.distance(Vec3::X) < 1e-4 && turned.angle_between(turn) < 1e-3);
        assert_eq!(find("shell_1 00000002", Vec3::X, turn), None);
        assert_eq!(find("duck 3f2a91c0", Vec3::X, turn), None);

        // This is how the game turns a seat that hangs still.
        let (number, hinge) = seat();
        let turn = Quat::from_xyzw(-0.549_198_1, -0.445_400_36, 0.445_400_36, 0.549_198_1);
        let (object, _, turned) = find("SwingSeat 8d1ebaba", hinge.translation, turn).unwrap();
        assert_eq!(object, number);
        assert!(turned.angle_between(hinge.rotation) < 1e-3);
        assert_eq!(find("SwingSeat 8d1ebaba", Vec3::X, turn), None);
    }

    #[test]
    fn a_swing_follows_whoever_sits_on_it() {
        let (_, hinge) = seat();
        // Somebody swings for 2 seconds, and then walks away.
        let out = 0.6_f32;
        let rider = |moment: Duration| {
            let way = vec3(-out.sin(), 0.0, -out.cos()) * 102.0;
            let far = if moment.as_secs() < 2 { 0.0 } else { 300.0 };
            vec![Someone {
                player: PlayerId::YOU,
                place: place(hinge.transform_point(way + Vec3::Y * far)),
                yaw: 0.0,
                tilt: Vec2::ZERO,
            }]
        };
        let angle = |millis| {
            let found = swing(vec![seat()], Duration::from_millis(millis), rider);
            let swung = found.first()?;
            assert_eq!(swung.place, hinge.translation);
            assert_eq!(swung.rider.is_some(), millis < 2000);
            Some(swung.turn.angle_between(hinge.rotation))
        };
        assert!((angle(1000).unwrap() - out).abs() < 1e-3);
        let empty = angle(2450).unwrap();
        assert!((empty - out / 2.0).abs() < 1e-3, "{empty}");
        assert_eq!(angle(3100), None);
    }
}
