//! Puts the tops of dandelions on the map, which the game only adds while it runs.

use std::time::Duration;

use bevy::math::Affine3A;
use bevy::prelude::*;
use lycan_render::{Effect, EffectKind, Land, Scenery, Thing};

use super::gear::seen_from;

/// Is how high the fluffy part is above the ground, in inches.
const FLUFFY: f32 = 85.182;

/// Is the top of a dandelion on the map.
#[derive(Component, Debug)]
pub(crate) struct Top;

/// Lets the dandelions of a new map grow.
pub(crate) fn grow(
    mut commands: Commands,
    (land, scenery): (Res<Land>, Res<Scenery>),
    mut shown: Local<Vec<Affine3A>>,
    mut tops: Query<(Entity, &mut Visibility), With<Top>>,
) {
    let visibility = match *scenery {
        Scenery::Hidden => Visibility::Hidden,
        Scenery::Cut | Scenery::Whole => Visibility::Inherited,
    };
    if *shown == land.dandelions() {
        for (_, mut old) in &mut tops {
            old.set_if_neq(visibility);
        }
        return;
    }
    for (top, _) in &tops {
        commands.entity(top).despawn();
    }
    land.dandelions().clone_into(&mut shown);
    for place in &*shown {
        let place = seen_from(&Transform::IDENTITY, *place);
        let thing = Thing(lycan_map::Thing::DANDELION.into());
        commands.spawn((Top, thing, place, visibility));
    }
}

/// Returns the fluff that all dandelions lose since a time since 1970.
pub(super) fn shed(land: &Land, scenery: Scenery, since: Duration) -> impl Iterator<Item = Effect> {
    /// Is how much later each dandelion loses a piece than the one before.
    const LATER: Duration = Duration::from_millis(130);
    let all = land.dandelions().iter().zip(0..);
    let all = all.filter(move |_| scenery != Scenery::Hidden);
    all.map(move |(place, number)| Effect {
        kind: EffectKind::Shedding,
        place: *place * Affine3A::from_translation(Vec3::Z * FLUFFY),
        begin: since + LATER * number,
        // Each piece counts on from this.
        seed: number << 24,
    })
}
