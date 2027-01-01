//! Puts rods, bobbers, lines and fish where people have them.

use std::f32::consts::{FRAC_PI_2, PI};
use std::sync::Arc;
use std::time::Duration;

use bevy::ecs::system::SystemParam;
use bevy::math::Affine3A;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use lycan_map::{Grip, Placed};
use lycan_recording::METERS;
use lycan_render::{Cast, Flops, Line, Skeleton, Thing};

use super::act::Act;
use super::{Figure, fish, line};
use crate::playback::Playback;
use crate::recording::{Kit, Opened};

/// Is how long the game waits for the animation to take or stow a rod.
const PATIENCE: Duration = Duration::from_secs(1);
/// Is how long a bobber takes back to its rod.
const RETURN: Duration = Duration::from_secs(1);
/// Is how close to its place on the rod a bobber counts as back, in inches.
const NEAR: f32 = 4.0;

/// Says what a thing below a figure is for, which nobody has twice.
#[derive(Clone, Component, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) enum Role {
    Rod,
    Bobber,
    Catch,
    Shown,
}

/// Is the time since 1970 at which a shiny fish began to shine, if it is one.
#[derive(Clone, Component, Copy, Debug, Default, PartialEq)]
pub(crate) struct Glitter(pub(super) Option<Duration>);

/// Is a thing that somebody has.
pub(super) struct Held {
    pub(super) role: Role,
    pub(super) name: Arc<str>,
    pub(super) flops: Flops,
    pub(super) glitter: Glitter,
    /// Is where it is on the map, in inches with z up.
    pub(super) place: Affine3A,
}

/// Is what a thing looked like in the last frame.
type Own = (&'static Thing, &'static Flops, &'static Glitter);

/// Has everything that people had in the last frame.
#[derive(SystemParam)]
pub(crate) struct Spawned<'w, 's> {
    things: Query<'w, 's, (Entity, &'static ChildOf, &'static Role, Own)>,
    lines: Query<'w, 's, (Entity, &'static ChildOf, &'static mut Line)>,
}

/// Puts the things of everyone where they are at the shown moment.
pub(crate) fn hold(
    mut commands: Commands,
    playback: Res<Playback>,
    opened: Option<Res<Opened>>,
    cast: Res<Cast>,
    figures: Query<(Entity, &Figure, &Skeleton, &Act)>,
    mut places: Query<&mut Transform>,
    mut spawned: Spawned,
) {
    let (Some(opened), Some(grip)) = (opened, cast.grip()) else {
        return;
    };
    let now = opened.begin.since_epoch() + playback.moment;
    let motions = opened.motions();
    let mut old: HashMap<_, _> = spawned
        .things
        .iter()
        .map(|(entity, on, role, own)| ((on.parent(), *role), (entity, own)))
        .collect();
    let mut strings: HashMap<_, _> = spawned
        .lines
        .iter_mut()
        .map(|(entity, on, line)| (on.parent(), (entity, line)))
        .collect();
    for (owner, figure, skeleton, act) in &figures {
        if !act.is_new {
            // Nothing moved, so everything stays where it is.
            old.retain(|(on, _), _| *on != owner);
            strings.remove(&owner);
            continue;
        }
        let Some(kit) = motions.gear.kit(figure.0) else {
            continue;
        };
        let Ok(stand) = places.get(owner).copied() else {
            continue;
        };
        let (Some(hand), Some(palm)) = (
            hand(kit, act, now, skeleton, &grip),
            skeleton.on_map(grip.fish).map(affine),
        ) else {
            continue;
        };
        let rest = hand * grip.bobber;
        let tip = rest.translation.into();
        if let Some(new) = line::line(kit, now, tip) {
            let place = seen_from(&stand, Affine3A::from_translation(tip)) * new.stretch();
            match strings.remove(&owner) {
                Some((entity, mut line)) => {
                    line.set_if_neq(new);
                    if let Ok(mut old) = places.get_mut(entity) {
                        *old = place;
                    }
                }
                None => {
                    commands.spawn((new, place, ChildOf(owner)));
                }
            }
        }
        let caught = fish::caught(kit, act, now, &cast, palm);
        let shown = fish::shown(kit, act, now, &cast, palm);
        let fish = caught.into_iter().chain(shown);
        for held in held(kit, now, hand, rest).into_iter().chain(fish) {
            let place = seen_from(&stand, held.place);
            let name = &held.name;
            match old.remove(&(owner, held.role)) {
                Some((entity, (thing, flops, glitter))) => {
                    if thing.0 != *name {
                        commands.entity(entity).insert(Thing(Arc::clone(name)));
                    }
                    if (*flops, *glitter) != (held.flops, held.glitter) {
                        commands.entity(entity).insert((held.flops, held.glitter));
                    }
                    if let Ok(mut old) = places.get_mut(entity) {
                        *old = place;
                    }
                }
                None => {
                    let thing = Thing(Arc::clone(name));
                    let look = (held.flops, held.glitter);
                    commands.spawn((thing, held.role, look, place, ChildOf(owner)));
                }
            }
        }
    }
    let strings = strings.into_values().map(|(entity, _)| entity);
    let old = old.into_values().map(|(entity, _)| entity);
    for entity in old.chain(strings) {
        // Some went away together with their figure.
        commands.entity(entity).try_despawn();
    }
}

/// Returns where the hand is that holds a rod, or would be if it is on the back.
fn hand(kit: &Kit, act: &Act, now: Duration, body: &Skeleton, grip: &Grip) -> Option<Affine3A> {
    Some(match is_in_hand(kit, act, now) {
        true => affine(body.on_map(grip.hand)?),
        false => affine(body.on_map(body.attachment(grip.back))?) * grip.stowed,
    })
}

/// Returns everything that somebody has, with where the hand and the bobber of their rod belong.
fn held(kit: &Kit, now: Duration, hand: Affine3A, rest: Affine3A) -> Vec<Held> {
    let bobber = match away(kit, now, rest.translation.into()) {
        // The game doesn't turn it in the water.
        Some(place) => Affine3A::from_translation(place),
        None => rest,
    };
    let things = [
        (Role::Rod, &kit.rods, hand),
        (Role::Bobber, &kit.bobbers, bobber),
    ];
    let held = things.into_iter().filter_map(|(role, kinds, place)| {
        let name = Arc::clone(kinds.near(now)?);
        Some(Held {
            role,
            name,
            flops: Flops::default(),
            glitter: Glitter::default(),
            place,
        })
    });
    held.collect()
}

/// Returns where a bobber is that is not at its place on the rod.
pub(super) fn away(kit: &Kit, now: Duration, rest: Vec3) -> Option<Vec3> {
    let (since, is_out) = kit.is_out.at(now)?;
    let place = match is_out {
        true => kit.bobber.between(now)?,
        false if since < RETURN => {
            let (_, start) = kit.bobber.at(now.checked_sub(since)?)?;
            returning(*start, rest, since.div_duration_f32(RETURN))
        }
        false => return None,
    };
    (place.distance(rest) > NEAR).then_some(place)
}

/// Returns where a bobber is after a share of its way back, which goes in a bow over the rod.
fn returning(from: Vec3, to: Vec3, share: f32) -> Vec3 {
    // These are the slopes of the curves in the game.
    let forward = curve(share, [0.0, 1.0], [PI, 0.0]);
    let up = curve(share, [0.0, 1.0], [2.8966, -3.3158]);
    from + (to - from) * vec3(forward, forward, up)
}

/// Returns the height of a curve with these heights and slopes at both of its ends.
pub(super) fn curve(share: f32, [from, to]: [f32; 2], [start, end]: [f32; 2]) -> f32 {
    let (left, both) = (1.0 - share, share * (1.0 - share));
    let line = from * left * left * (1.0 + 2.0 * share) + to * share * share * (1.0 + 2.0 * left);
    line + both * (start * left - end * share)
}

/// Returns whether somebody has their rod in the hand, which changes in the middle of an animation.
fn is_in_hand(kit: &Kit, act: &Act, now: Duration) -> bool {
    let Some((since, is_wanted)) = kit.held.at(now) else {
        return false;
    };
    match act.last_within(&["hold_item", "holster_item"], now, since) {
        Some((_, event)) => &*event.name == "hold_item",
        None => *is_wanted == (since > PATIENCE),
    }
}

fn affine(placed: Placed) -> Affine3A {
    Affine3A::from_rotation_translation(placed.turn, placed.place)
}

/// Turns a place on the map in inches with z up into what a figure sees that stands there.
pub(super) fn seen_from(figure: &Transform, place: Affine3A) -> Transform {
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
    fn a_bobber_returns_in_a_bow() {
        let at = |millis| UnixTime::from_millis(millis);
        let place = |kit: &Kit, millis| away(kit, at(millis).since_epoch(), Vec3::ZERO);
        let mut kit = Kit::default();
        assert_eq!(place(&kit, 0), None);
        let far = vec3(100.0, 0.0, -50.0);
        kit.is_out.add(at(1000), true);
        kit.bobber.add(at(1000), Vec3::X);
        kit.bobber.add(at(2000), far);
        kit.is_out.add(at(5000), false);
        assert_eq!(place(&kit, 1100), None, "it is still at the rod");
        assert_eq!(place(&kit, 4000), Some(far));
        assert_eq!(place(&kit, 5000), Some(far));
        let late = place(&kit, 5700).unwrap();
        assert!(late.x > 0.0 && late.x < 30.0 && late.z > 10.0, "{late}");
        assert_eq!(place(&kit, 6000), None);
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
