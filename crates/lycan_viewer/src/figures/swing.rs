//! Lets ears, tails, hair and skirts swing after the bones that they hang on.

use bevy::prelude::*;
use lycan_render::Skeleton;

use super::act::Act;
use super::reel::Reel;

/// Swings all bones of those who moved, or who have something new on.
pub(crate) fn swing(mut figures: Query<(&Transform, &mut Skeleton, AnyOf<(&Act, &Reel)>)>) {
    figures
        .par_iter_mut()
        .for_each(|(stand, mut skeleton, (act, reel))| {
            let act = act.map(|act| (act.is_new, act.swings));
            let Some((is_new, steps)) = act.or(reel.map(|reel| (reel.is_new, reel.swings))) else {
                return;
            };
            if is_new || skeleton.has_new_swings() {
                skeleton.swing(stand, steps);
            }
        });
}
