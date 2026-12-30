//! Finds out which small effects there are at the shown moment.

use std::f32::consts::FRAC_PI_2;

use bevy::math::Affine3A;
use bevy::prelude::*;
use lycan_recording::METERS;
use lycan_render::{Cast, Effect, EffectKind, Effects, Flops, Thing};

use super::dew::Dew;
use super::gear::Glitter;
use super::wake::Wake;
use crate::playback::Playback;
use crate::recording::Opened;

/// Shows the effects of this moment.
pub(crate) fn stir(
    playback: Res<Playback>,
    opened: Option<Res<Opened>>,
    cast: Res<Cast>,
    wakes: Query<&Wake>,
    dew: Res<Dew>,
    shiny: Query<(&Glitter, &Thing, &Flops, &GlobalTransform)>,
    mut effects: ResMut<Effects>,
) {
    let sparkles = shiny.iter().filter_map(|(glitter, thing, flops, place)| {
        let age = glitter.0?;
        let [low, high] = cast.catch(&thing.0)?.space;
        let middle = Affine3A::from_translation(low.midpoint(high));
        Some(Effect {
            kind: EffectKind::Sparkles { size: high - low },
            place: on_map(place) * middle,
            age,
            seed: u32::from(flops.start),
        })
    });
    let now = opened.map(|opened| opened.begin.since_epoch() + playback.moment);
    let stirred = now.into_iter();
    let stirred = stirred.flat_map(|now| wakes.iter().flat_map(move |wake| wake.effects(now)));
    let found = Effects(
        sparkles
            .chain(stirred)
            .chain(dew.bursts.iter().copied())
            .collect(),
    );
    effects.set_if_neq(found);
}

/// Returns a place in inches with z up.
fn on_map(place: &GlobalTransform) -> Affine3A {
    let turn = Quat::from_rotation_x(FRAC_PI_2);
    Affine3A::from_scale_rotation_translation(Vec3::splat(1.0 / METERS), turn, Vec3::ZERO)
        * place.affine()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_are_in_inches_with_z_up() {
        let place = GlobalTransform::from_translation(vec3(1.0, 2.0, -3.0) * METERS);
        let place = on_map(&place).translation;
        assert!(place.abs_diff_eq(vec3a(1.0, 3.0, 2.0), 1e-4), "{place}");
    }
}
