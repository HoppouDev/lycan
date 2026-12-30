//! Lets ears, tails, hair and skirts swing after the bones that they hang on.

use std::f32::consts::FRAC_PI_2;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use lycan_map::{Placed, Weight};
use lycan_recording::METERS;
use lycan_render::Swings;

use super::act::Act;

/// Has all bones and what they hang on.
#[derive(SystemParam)]
pub(crate) struct Bones<'w, 's> {
    pub(super) places: Query<'w, 's, &'static mut Transform>,
    parents: Query<'w, 's, &'static ChildOf>,
    acts: Query<'w, 's, (Entity, &'static Act)>,
}

impl Bones<'_, '_> {
    /// Returns where something is on the map in inches with z up, as the game counts.
    pub(super) fn on_map(&self, entity: Entity) -> Placed {
        let mut whole = Transform::IDENTITY;
        for entity in std::iter::once(entity).chain(self.parents.iter_ancestors(entity)) {
            if let Ok(place) = self.places.get(entity) {
                whole = *place * whole;
            }
        }
        let turn = Quat::from_rotation_x(FRAC_PI_2);
        Placed {
            place: turn * whole.translation / METERS,
            turn: turn * whole.rotation,
        }
    }

    fn turn(&self, bone: Entity) -> Quat {
        self.places
            .get(bone)
            .map_or(Quat::IDENTITY, |place| place.rotation)
    }

    /// Returns whose bone this is with what they do, and on how many others it hangs.
    fn owner(&self, bone: Entity) -> Option<((Entity, &Act), usize)> {
        let mut above = self.parents.iter_ancestors(bone).enumerate();
        above.find_map(|(count, entity)| Some((self.acts.get(entity).ok()?, count)))
    }
}

/// Swings all bones of people who moved, or who have something new on.
pub(crate) fn swing(mut bones: Bones, mut swings: Query<(Entity, &mut Swings)>) {
    let moving = swings.iter().filter_map(|(bone, swings)| {
        let ((owner, act), depth) = bones.owner(bone)?;
        let is_still = swings.weight.is_some() && !act.is_new;
        (!is_still).then_some((depth, bone, owner, act.swings))
    });
    let mut moving: Vec<_> = moving.collect();
    // Bones hang on others that swing as well, and those have to be there first.
    moving.sort_by_key(|(depth, ..)| *depth);
    for (_, bone, owner, steps) in moving {
        let (Ok((_, mut swings)), Ok(parent)) = (swings.get_mut(bone), bones.parents.get(bone))
        else {
            continue;
        };
        let above = bones.on_map(parent.parent());
        let root = bones.on_map(owner).place;
        let still = Placed {
            place: above.place + above.turn * swings.rest.place,
            turn: above.turn * swings.rest.turn,
        };
        let swing = swings.swing;
        let weight = match (swings.weight, steps) {
            (Some(mut weight), Some(steps)) => {
                weight.follow(&swing, still, root, steps);
                weight
            }
            _ => Weight::new(&swing, still, root),
        };
        swings.weight = Some(weight);
        let lean = swing.lean.zip(swings.legs).map(|(lean, legs)| {
            let hip = bones.parents.get(legs[0]).map(ChildOf::parent);
            let hip = hip.map_or(Quat::IDENTITY, |hip| bones.on_map(hip).turn);
            lean.turn(legs.map(|leg| bones.turn(leg)), hip)
        });
        let swung = swing.swung(&weight, still, lean.unwrap_or_default());
        let back = above.turn.conjugate();
        if let Ok(mut place) = bones.places.get_mut(bone) {
            *place = Transform::from_translation(back * (swung.place - above.place))
                .with_rotation((back * swung.turn).normalize());
        }
    }
}

#[cfg(test)]
mod tests {
    use lycan_map::Swing;

    use super::*;

    #[test]
    fn hair_hangs_down_however_someone_is_turned() {
        let mut app = App::new();
        app.add_systems(Update, swing);
        let world = app.world_mut();
        let turn = Quat::from_rotation_y(2.0) * Quat::from_rotation_z(0.5);
        let place = Transform::from_xyz(3.0, 1.0, 9.0).with_rotation(turn);
        let figure = world.spawn((place, Act::default())).id();
        let inches = Transform::from_rotation(Quat::from_rotation_x(-FRAC_PI_2))
            .with_scale(Vec3::splat(METERS));
        let root = world.spawn((inches, ChildOf(figure))).id();
        let head = Transform::from_xyz(0.0, 0.0, 40.0);
        let head = world.spawn((head, ChildOf(root))).id();
        let swings = Swings {
            swing: Swing {
                bone: 0,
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
            },
            legs: None,
            rest: Placed {
                place: Vec3::Y,
                turn: Quat::IDENTITY,
            },
            weight: None,
        };
        let hair = (Transform::default(), swings, ChildOf(head));
        let hair = world.spawn(hair).id();
        app.update();

        let world = app.world();
        let places = [figure, root, head, hair].map(|part| *world.get::<Transform>(part).unwrap());
        let whole = places.into_iter().reduce(|above, below| above * below);
        let way = whole.unwrap().rotation * Vec3::X;
        assert!(way.y < -0.95, "it points to {way}");
        assert!(places[3].translation.distance(Vec3::Y) < 1e-3);
    }
}
