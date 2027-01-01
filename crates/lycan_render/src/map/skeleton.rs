//! Keeps the bones of a character in a list, which is much faster to go through than entities.
//!
//! Each bone also has an entity, but that only gets the finished place, for the meshes that follow it.

use std::f32::consts::FRAC_PI_2;

use bevy::math::Affine3A;
use bevy::prelude::*;
use lycan_map::{Placed, Swing, Weight};
use lycan_recording::METERS;

/// Has all bones of a character, which are in inches with z up, and those that swing.
///
/// Those of the body come first, in the order of the wardrobe, and then the named places on it.
/// Whoever moves them calls [`Skeleton::pose`] and then [`Skeleton::settle`] or [`Skeleton::swing`].
#[derive(Component, Debug)]
pub struct Skeleton {
    joints: Vec<Joint>,
    swings: Vec<Swings>,
    /// Counts the bones of the body.
    bones: usize,
    /// Counts the joints and swings that stay with a new outfit.
    own: [usize; 2],
    /// Is how the root below the character is turned and scaled.
    root: Transform,
    stand: Stand,
}

/// Is a bone or a named place.
#[derive(Debug)]
struct Joint {
    entity: Entity,
    /// Is what it hangs on, which always comes before it.
    above: Option<usize>,
    /// Is where it is, seen from there.
    place: Placed,
    /// Is where it is on the map.
    whole: Placed,
    /// Is the number of its swing.
    swing: Option<usize>,
}

/// Says how a bone swings while the character moves.
#[derive(Clone, Debug)]
struct Swings {
    /// Has its values, in which bones are only those of a piece.
    swing: Swing,
    /// Are both legs with which it turns, if it does.
    legs: Option<[usize; 2]>,
    /// Is where the bone is while it does not swing, seen from the one that it hangs on.
    rest: Placed,
    /// Is missing until the bone starts to swing.
    weight: Option<Weight>,
}

/// Is where the character stands.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Stand {
    /// Is the place of its entity.
    place: Affine3A,
    /// Is the same on the map.
    feet: Vec3,
    /// Is where its bones begin.
    root: Placed,
    scale: f32,
}

impl Stand {
    fn new(place: &Transform, root: &Transform) -> Self {
        let up = Quat::from_rotation_x(FRAC_PI_2);
        let whole = *place * *root;
        Stand {
            place: place.compute_affine(),
            feet: up * place.translation / METERS,
            root: Placed {
                place: up * whole.translation / METERS,
                turn: up * whole.rotation,
            },
            scale: whole.scale.x / METERS,
        }
    }
}

/// Returns where something is that hangs on something else.
fn on(above: &Placed, place: &Placed, scale: f32) -> Placed {
    Placed {
        place: above.place + above.turn * (place.place * scale),
        turn: above.turn * place.turn,
    }
}

impl Skeleton {
    /// Creates one without bones below a root that is turned and scaled like this.
    pub(super) fn new(root: Transform) -> Self {
        Skeleton {
            joints: Vec::new(),
            swings: Vec::new(),
            bones: 0,
            own: [0; 2],
            stand: Stand::new(&Transform::IDENTITY, &root),
            root,
        }
    }

    /// Adds a bone that hangs on another one, and returns its number.
    pub(super) fn hang(&mut self, entity: Entity, above: Option<usize>, place: Placed) -> usize {
        let base = above.map_or(self.stand.root, |above| self.joints[above].whole);
        self.joints.push(Joint {
            entity,
            above,
            place,
            whole: on(&base, &place, self.stand.scale),
            swing: None,
        });
        self.joints.len() - 1
    }

    /// Lets a bone swing, where `numbers` are those of all bones of its piece.
    pub(super) fn let_swing(&mut self, swing: Swing, numbers: &[usize]) {
        let bone = numbers[swing.bone];
        self.joints[bone].swing = Some(self.swings.len());
        self.swings.push(Swings {
            swing,
            legs: swing.lean.map(|lean| lean.legs.map(|leg| numbers[leg])),
            rest: self.joints[bone].place,
            weight: None,
        });
    }

    /// Says that everything until now is a part of the body, which has this many bones.
    pub(super) fn keep(&mut self, bones: usize) {
        self.bones = bones;
        self.own = [self.joints.len(), self.swings.len()];
    }

    /// Takes off all that came with an outfit.
    pub(super) fn undress(&mut self) {
        self.joints.truncate(self.own[0]);
        self.swings.truncate(self.own[1]);
    }

    /// Returns the entity of a bone.
    pub(super) fn entity(&self, bone: usize) -> Entity {
        self.joints[bone].entity
    }

    /// Returns where all bones are in the world.
    pub(super) fn places(&self) -> impl Iterator<Item = Vec3> {
        self.joints.iter().map(|joint| in_world(joint.whole.place))
    }

    /// Returns the number of a named place, which are in the order of the wardrobe.
    #[must_use]
    pub fn attachment(&self, number: usize) -> usize {
        self.bones + number
    }

    /// Returns where a bone is, seen from the one that it hangs on.
    #[must_use]
    pub fn place(&self, bone: usize) -> Option<Placed> {
        self.joints.get(bone).map(|joint| joint.place)
    }

    /// Returns where a bone is on the map, in inches with z up as the game counts.
    #[must_use]
    pub fn on_map(&self, bone: usize) -> Option<Placed> {
        self.joints.get(bone).map(|joint| joint.whole)
    }

    /// Returns where a bone is in the world.
    #[must_use]
    pub fn in_world(&self, bone: usize) -> Option<Vec3> {
        Some(in_world(self.on_map(bone)?.place))
    }

    /// Puts the bones of the body where a pose has them, each seen from the one that it hangs on.
    pub fn pose(&mut self, pose: &[Placed]) {
        for (joint, place) in self.joints[..self.bones].iter_mut().zip(pose) {
            joint.place = *place;
        }
    }

    /// Finds out where all bones are for a character at this place.
    pub fn settle(&mut self, stand: &Transform) {
        self.stand = Stand::new(stand, &self.root);
        for index in 0..self.joints.len() {
            self.joints[index].whole = self.whole(index);
        }
    }

    /// Does the same, and lets bones swing on for this many steps, or start over.
    pub fn swing(&mut self, stand: &Transform, steps: Option<u32>) {
        self.stand = Stand::new(stand, &self.root);
        for index in 0..self.joints.len() {
            if let Some(swing) = self.joints[index].swing {
                self.joints[index].place = self.swung(index, swing, steps);
            }
            self.joints[index].whole = self.whole(index);
        }
    }

    /// Returns whether any bone never swung until now, such as those of new clothes.
    #[must_use]
    pub fn has_new_swings(&self) -> bool {
        self.swings.iter().any(|swings| swings.weight.is_none())
    }

    /// Returns where the bone is on which another one hangs.
    fn above(&self, index: usize) -> Placed {
        let above = self.joints[index].above;
        above.map_or(self.stand.root, |above| self.joints[above].whole)
    }

    fn whole(&self, index: usize) -> Placed {
        let place = &self.joints[index].place;
        on(&self.above(index), place, self.stand.scale)
    }

    /// Lets a bone swing, and returns where it is then.
    fn swung(&mut self, index: usize, number: usize, steps: Option<u32>) -> Placed {
        let above = self.above(index);
        let swings = &self.swings[number];
        let still = on(&above, &swings.rest, self.stand.scale);
        let swing = swings.swing;
        let weight = match (swings.weight, steps) {
            (Some(mut weight), Some(steps)) => {
                weight.follow(&swing, still, self.stand.feet, steps);
                weight
            }
            _ => Weight::new(&swing, still, self.stand.feet),
        };
        let lean = swing.lean.zip(swings.legs).map(|(lean, legs)| {
            let hip = self.above(legs[0]).turn;
            lean.turn(legs.map(|leg| self.joints[leg].place.turn), hip)
        });
        self.swings[number].weight = Some(weight);
        let swung = swing.swung(&weight, still, lean.unwrap_or_default());
        let back = above.turn.conjugate();
        Placed {
            place: back * (swung.place - above.place) / self.stand.scale,
            turn: (back * swung.turn).normalize(),
        }
    }
}

/// Turns a place on the map into one in the world.
fn in_world(place: Vec3) -> Vec3 {
    vec3(place.x, place.z, -place.y) * METERS
}

/// Gives the entities of all bones that moved their places in the world, which Bevy does not calculate for them.
pub(super) fn publish(
    mut characters: Query<
        (&GlobalTransform, &mut Skeleton),
        Or<(Changed<GlobalTransform>, Changed<Skeleton>)>,
    >,
    mut places: Query<&mut GlobalTransform, Without<Skeleton>>,
) {
    let down = Quat::from_rotation_x(-FRAC_PI_2);
    for (place, mut skeleton) in &mut characters {
        if skeleton.stand.place != place.affine() {
            skeleton.settle(&place.compute_transform());
        }
        let scale = Vec3::splat(skeleton.stand.scale * METERS);
        for joint in &skeleton.joints {
            let Ok(mut place) = places.get_mut(joint.entity) else {
                continue;
            };
            let Placed { place: at, turn } = joint.whole;
            let whole = Affine3A::from_scale_rotation_translation(scale, down * turn, in_world(at));
            place.set_if_neq(whole.into());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INCHES: f32 = 2.0;

    fn root() -> Transform {
        Transform::from_rotation(Quat::from_rotation_x(-FRAC_PI_2))
            .with_scale(Vec3::splat(METERS * INCHES))
    }

    fn stand() -> Transform {
        let turn = Quat::from_rotation_y(2.0) * Quat::from_rotation_z(0.5);
        Transform::from_xyz(3.0, 1.0, 9.0).with_rotation(turn)
    }

    fn placed(place: Vec3, turn: Quat) -> Placed {
        Placed { place, turn }
    }

    #[test]
    fn bones_are_where_bevy_would_put_them() {
        let mut skeleton = Skeleton::new(root());
        let parts = [
            placed(Vec3::Z * 20.0, Quat::from_rotation_x(0.3)),
            placed(vec3(1.0, 2.0, 15.0), Quat::from_rotation_y(-0.7)),
            placed(Vec3::X * 5.0, Quat::from_rotation_z(1.2)),
        ];
        let mut app = App::new();
        app.add_plugins(TransformPlugin)
            .add_systems(PostUpdate, publish.after(TransformSystems::Propagate));
        let world = app.world_mut();
        let transform =
            |place: &Placed| Transform::from_translation(place.place).with_rotation(place.turn);
        let figure = world.spawn(stand()).id();
        let mut above = world.spawn((root(), ChildOf(figure))).id();
        let mut pairs = Vec::new();
        for (index, place) in parts.iter().enumerate() {
            above = world.spawn((transform(place), ChildOf(above))).id();
            let own = world.spawn(GlobalTransform::default()).id();
            skeleton.hang(own, index.checked_sub(1), *place);
            pairs.push((own, above));
        }
        world.entity_mut(figure).insert(skeleton);
        app.update();
        let place = |entity| *app.world().get::<GlobalTransform>(entity).unwrap();
        for (own, expected) in pairs {
            let (own, expected) = (place(own).affine(), place(expected).affine());
            assert!(own.abs_diff_eq(expected, 1e-4), "{own} is not {expected}");
        }
    }

    #[test]
    fn hair_hangs_down_however_someone_is_turned() {
        let mut skeleton = Skeleton::new(root());
        let head = placed(Vec3::Z * 40.0, Quat::IDENTITY);
        let head = skeleton.hang(Entity::PLACEHOLDER, None, head);
        let hair = placed(Vec3::Y, Quat::IDENTITY);
        let hair = skeleton.hang(Entity::PLACEHOLDER, Some(head), hair);
        let swing = Swing {
            bone: 1,
            start: Vec3::ZERO,
            end: Vec3::X * 10.0,
            haste: 16.0,
            stiffness: 0.01,
            damping: 1.0,
            radius: 100.0,
            mass: 1.0,
            gravity: 100.0,
            calm: 0.0,
            lean: None,
        };
        skeleton.let_swing(swing, &[head, hair]);
        assert!(skeleton.has_new_swings());
        skeleton.swing(&stand(), None);
        assert!(!skeleton.has_new_swings());
        let way = skeleton.on_map(hair).unwrap().turn * Vec3::X;
        assert!(way.z < -0.95, "it points to {way}");
        let place = skeleton.place(hair).unwrap().place;
        assert!(
            place.distance(Vec3::Y) < 1e-3,
            "it left the head for {place}"
        );
    }

    #[test]
    fn clothes_come_off_and_the_body_stays() {
        let mut skeleton = Skeleton::new(root());
        let still = placed(Vec3::Z, Quat::IDENTITY);
        let hand = skeleton.hang(Entity::PLACEHOLDER, None, still);
        skeleton.hang(Entity::PLACEHOLDER, Some(hand), still);
        skeleton.keep(1);
        assert_eq!(skeleton.attachment(0), 1);
        skeleton.hang(Entity::PLACEHOLDER, Some(hand), still);
        assert!(skeleton.on_map(2).is_some());
        skeleton.undress();
        assert!(skeleton.on_map(1).is_some() && skeleton.on_map(2).is_none());
    }
}
