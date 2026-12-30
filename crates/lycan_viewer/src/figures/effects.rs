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
    let stirred = newest_prints(stirred.collect());
    let found = Effects(
        sparkles
            .chain(stirred)
            .chain(dew.bursts.iter().copied())
            .collect(),
    );
    effects.set_if_neq(found);
}

/// Leaves out the oldest prints when there are more than the game shows.
fn newest_prints(mut effects: Vec<Effect>) -> Vec<Effect> {
    /// Is how many the game shows at once.
    const MOST: usize = 128;
    let is_print = |effect: &Effect| matches!(effect.kind, EffectKind::Print { .. });
    effects.sort_by(|one, other| {
        let order = is_print(other).cmp(&is_print(one));
        order.then(one.age.total_cmp(&other.age))
    });
    let prints = effects.iter().filter(|effect| is_print(effect)).count();
    effects.drain(MOST.min(prints)..prints);
    effects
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
    fn only_the_oldest_prints_are_left_out() {
        let effect = |kind, age| Effect {
            kind,
            place: Affine3A::IDENTITY,
            age,
            seed: 0,
        };
        let print = EffectKind::Print {
            ahead: Vec3::X,
            normal: Vec3::Z,
            has_shoes: true,
        };
        let mut effects = vec![effect(EffectKind::Splash, 2.0)];
        effects.extend((0..200).map(|i| effect(print, i as f32 / 100.0)));
        let left = newest_prints(effects);
        assert_eq!(left.len(), 129);
        assert_eq!((left[127].age, left[128].kind), (1.27, EffectKind::Splash));
    }

    #[test]
    fn places_are_in_inches_with_z_up() {
        let place = GlobalTransform::from_translation(vec3(1.0, 2.0, -3.0) * METERS);
        let place = on_map(&place).translation;
        assert!(place.abs_diff_eq(vec3a(1.0, 3.0, 2.0), 1e-4), "{place}");
    }
}
