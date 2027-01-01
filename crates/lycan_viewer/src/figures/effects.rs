//! Finds out which small effects there are at the shown moment.

use std::f32::consts::FRAC_PI_2;

use bevy::math::Affine3A;
use bevy::prelude::*;
use lycan_recording::METERS;
use lycan_render::{Cast, Effect, EffectKind, Effects, Flops, Land, Scenery, Thing};

use super::animals::Animal;
use super::dandelions::{Flights, shed};
use super::dew::Dew;
use super::fireworks;
use super::gear::Glitter;
use super::wake::Wake;
use crate::playback::Playback;
use crate::recording::Opened;

/// Shows the effects of this moment.
pub(crate) fn stir(
    playback: Res<Playback>,
    opened: Option<Res<Opened>>,
    (cast, land, scenery): (Res<Cast>, Res<Land>, Res<Scenery>),
    (wakes, animals): (Query<&Wake>, Query<&Animal>),
    (dew, flights): (Res<Dew>, Res<Flights>),
    shiny: Query<(&Glitter, &Thing, &Flops, &GlobalTransform)>,
    mut effects: ResMut<Effects>,
) {
    let sparkles = shiny.iter().filter_map(|(glitter, thing, flops, place)| {
        let begin = glitter.0?;
        let [low, high] = cast.catch(&thing.0)?.space;
        let middle = Affine3A::from_translation(low.midpoint(high));
        Some(Effect {
            kind: EffectKind::Sparkles { size: high - low },
            place: on_map(place) * middle,
            begin,
            seed: u32::from(flops.start),
        })
    });
    let fireworks = opened.iter().flat_map(|opened| {
        let now = opened.begin.since_epoch() + playback.moment;
        fireworks::effects(&opened.motions(), now)
    });
    let begin = (opened.as_ref()).map(|opened| opened.begin.since_epoch());
    let fluff = begin.into_iter();
    let fluff = fluff.flat_map(|begin| shed(&land, *scenery, begin));
    let now = begin.map(|begin| begin + playback.moment);
    let stirred = now.into_iter();
    let stirred = stirred.flat_map(|now| wakes.iter().flat_map(move |wake| wake.effects(now)));
    let stirred = newest_prints(stirred.collect());
    let all: Vec<_> = sparkles
        .chain(stirred)
        .chain(fluff)
        .chain(now.into_iter().flat_map(|now| flights.effects(now)))
        .chain(fireworks)
        .chain(
            now.into_iter()
                .flat_map(|now| animals.iter().flat_map(move |one| one.effects(now))),
        )
        .chain(dew.bursts.iter().copied())
        .collect();
    // Time goes on without any effects, which nobody has to know.
    let now = now.filter(|_| !all.is_empty()).unwrap_or_default();
    effects.set_if_neq(Effects { all, now });
}

/// Leaves out the oldest prints when there are more than the game shows.
fn newest_prints(mut effects: Vec<Effect>) -> Vec<Effect> {
    /// Is how many the game shows at once.
    const MOST: usize = 128;
    let is_print = |effect: &Effect| matches!(effect.kind, EffectKind::Print { .. });
    effects.sort_by(|one, other| {
        let order = is_print(other).cmp(&is_print(one));
        order.then(other.begin.cmp(&one.begin))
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
    use std::time::Duration;

    use super::*;

    #[test]
    fn only_the_oldest_prints_are_left_out() {
        let effect = |kind, millis| Effect {
            kind,
            place: Affine3A::IDENTITY,
            begin: Duration::from_millis(millis),
            seed: 0,
        };
        let print = EffectKind::Print {
            ahead: Vec3::X,
            normal: Vec3::Z,
            has_shoes: true,
        };
        let mut effects = vec![effect(EffectKind::Splash, 0)];
        effects.extend((0..200).map(|i| effect(print, i * 10)));
        let left = newest_prints(effects);
        assert_eq!(left.len(), 129);
        let oldest = Duration::from_millis(720);
        assert_eq!(
            (left[127].begin, left[128].kind),
            (oldest, EffectKind::Splash)
        );
    }

    #[test]
    fn places_are_in_inches_with_z_up() {
        let place = GlobalTransform::from_translation(vec3(1.0, 2.0, -3.0) * METERS);
        let place = on_map(&place).translation;
        assert!(place.abs_diff_eq(vec3a(1.0, 3.0, 2.0), 1e-4), "{place}");
    }
}
