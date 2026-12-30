//! Puts rods where people have them.

use std::f32::consts::FRAC_PI_2;
use std::sync::Arc;
use std::time::Duration;

use bevy::math::Affine3A;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use lycan_map::{Grip, Placed};
use lycan_recording::METERS;
use lycan_render::{Cast, Rig, Thing};

use super::Figure;
use super::act::Act;
use super::swing::Bones;
use crate::playback::Playback;
use crate::recording::{Kit, Opened};

/// Is how long the game waits for the animation to take or stow a rod.
const PATIENCE: Duration = Duration::from_secs(1);

/// Says what a thing below a figure is for, which nobody has twice.
#[derive(Clone, Component, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) enum Role {
    Rod,
}

/// Is a thing that somebody has.
struct Held {
    role: Role,
    name: Arc<str>,
    /// Is where it is on the map, in inches with z up.
    place: Affine3A,
}

/// Puts the things of everyone where they are at the shown moment.
pub(crate) fn hold(
    mut commands: Commands,
    playback: Res<Playback>,
    opened: Option<Res<Opened>>,
    cast: Res<Cast>,
    figures: Query<(Entity, &Figure, &Rig, &Act)>,
    mut bones: Bones,
    things: Query<(Entity, &ChildOf, &Role, &Thing)>,
) {
    let (Some(opened), Some(grip)) = (opened, cast.grip()) else {
        return;
    };
    let now = opened.begin.since_epoch() + playback.moment;
    let motions = opened.motions();
    let mut old: HashMap<_, _> = things
        .iter()
        .map(|(entity, on, role, thing)| ((on.parent(), *role), (entity, thing)))
        .collect();
    for (owner, figure, rig, act) in &figures {
        if !act.is_new {
            // Nothing moved, so everything stays where it is.
            old.retain(|(on, _), _| *on != owner);
            continue;
        }
        let Some(kit) = motions.gear.kit(figure.0) else {
            continue;
        };
        let Ok(stand) = bones.places.get(owner).copied() else {
            continue;
        };
        for held in [rod(kit, act, now, rig, &grip, &bones)]
            .into_iter()
            .flatten()
        {
            let place = seen_from(&stand, held.place);
            let name = &held.name;
            match old.remove(&(owner, held.role)) {
                Some((entity, thing)) => {
                    if thing.0 != *name {
                        commands.entity(entity).insert(Thing(Arc::clone(name)));
                    }
                    if let Ok(mut old) = bones.places.get_mut(entity) {
                        *old = place;
                    }
                }
                None => {
                    let thing = Thing(Arc::clone(name));
                    commands.spawn((thing, held.role, place, ChildOf(owner)));
                }
            }
        }
    }
    for (entity, _) in old.into_values() {
        // Some went away together with their figure.
        commands.entity(entity).try_despawn();
    }
}

/// Returns the rod of somebody, which is in their hand or on their back.
fn rod(kit: &Kit, act: &Act, now: Duration, rig: &Rig, grip: &Grip, bones: &Bones) -> Option<Held> {
    let place = match is_in_hand(kit, act, now) {
        true => affine(bones.on_map(rig.bones[grip.hand])),
        false => affine(bones.on_map(rig.attachments[grip.back])) * grip.stowed,
    };
    Some(Held {
        role: Role::Rod,
        name: Arc::clone(kit.rods.near(now)?),
        place,
    })
}

/// Returns whether somebody has their rod in the hand, which changes in the middle of an animation.
fn is_in_hand(kit: &Kit, act: &Act, now: Duration) -> bool {
    let Some((since, is_wanted)) = kit.held.at(now) else {
        return false;
    };
    let last = act.last(&["hold_item", "holster_item"], now);
    match last.filter(|(ago, _)| *ago <= since) {
        Some((_, event)) => &*event.name == "hold_item",
        None => *is_wanted == (since > PATIENCE),
    }
}

fn affine(placed: Placed) -> Affine3A {
    Affine3A::from_rotation_translation(placed.turn, placed.place)
}

/// Turns a place on the map in inches with z up into what a figure sees that stands there.
fn seen_from(figure: &Transform, place: Affine3A) -> Transform {
    let turn = Quat::from_rotation_x(-FRAC_PI_2);
    let view = Affine3A::from_scale_rotation_translation(Vec3::splat(METERS), turn, Vec3::ZERO);
    let place = figure.compute_affine().inverse() * view * place;
    Transform::from_matrix(Mat4::from(place))
}

#[cfg(test)]
mod tests {
    use lycan_map::Event;
    use lycan_recording::UnixTime;

    use super::*;

    #[test]
    fn a_rod_changes_its_place_in_the_middle_of_an_animation() {
        let mut kit = Kit::default();
        let at = |millis| UnixTime::from_millis(millis).since_epoch();
        assert!(!is_in_hand(&kit, &Act::default(), at(0)));
        kit.held.add(UnixTime::from_millis(0), false);
        kit.held.add(UnixTime::from_millis(5000), true);
        let event = |name: &str| Event {
            name: name.into(),
            text: "".into(),
            number: 0.0,
        };
        let mut act = Act::default();
        assert!(!is_in_hand(&kit, &act, at(5200)));
        // Without any animation, the game gives up at some point.
        assert!(is_in_hand(&kit, &act, at(6200)));
        act.note(at(5333), event("hold_item"));
        assert!(is_in_hand(&kit, &act, at(5400)));
        kit.held.add(UnixTime::from_millis(9000), false);
        assert!(is_in_hand(&kit, &act, at(9100)));
        act.note(at(9333), event("holster_item"));
        assert!(!is_in_hand(&kit, &act, at(9400)));
    }

    #[test]
    fn a_figure_that_turned_sees_things_beside_it() {
        // It stands 1 m to the east and looks to the north.
        let turn = Quat::from_rotation_y(FRAC_PI_2);
        let figure = Transform::from_xyz(1.0, 0.0, 0.0).with_rotation(turn);
        let place = Affine3A::from_translation(vec3(1.0, 2.0, 3.0) / METERS);
        let seen = seen_from(&figure, place);
        assert!(
            seen.translation.abs_diff_eq(vec3(2.0, 3.0, 0.0), 1e-4),
            "{seen:?}"
        );
        assert!((seen.scale.x - METERS).abs() < 1e-6);
    }
}
