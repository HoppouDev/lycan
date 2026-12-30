//! Lets fish jump out of the water into the hands of people.

use std::f32::consts::FRAC_PI_2;
use std::sync::Arc;
use std::time::Duration;

use bevy::math::Affine3A;
use bevy::prelude::*;
use lycan_map::Hold;
use lycan_render::{Cast, Flops, Way};

use super::act::Act;
use super::gear::{Held, Role, curve};
use crate::recording::Kit;

/// Is after how much time every fish is in the hand, even if its jump is not known.
const LATE: Duration = Duration::from_secs(2);
/// Is how long a fish takes to vanish.
const VANISHING: Duration = Duration::from_millis(200);
/// Is how high a fish jumps over the hand in inches, and how many times higher a large one does.
const HEIGHT: f32 = 150.0;
const LARGER: f32 = 1.9;

/// Returns the fish that somebody pulled out of the water, once it can be seen.
pub(super) fn caught(
    kit: &Kit,
    act: &Act,
    now: Duration,
    cast: &Cast,
    palm: Affine3A,
) -> Option<Held> {
    let (since, fish) = kit.catches.at(now)?;
    let fish = fish.as_ref()?;
    let known = cast.catch(&fish.kind)?;
    let mut size = known.size(fish.length);
    if let Some((ago, _)) = act.last_within(&["fish_destroy"], now, since) {
        size *= 1.0 - ago.div_duration_f32(VANISHING);
    }
    if size <= 0.0 {
        return None;
    }
    let hold = known.caught;
    let place = match act.last_within(&["fish_launch"], now, since) {
        Some((ago, event)) if ago.as_secs_f32() < event.number => {
            let share = ago.as_secs_f32() / event.number;
            let height = HEIGHT * if known.is_large { LARGER } else { 1.0 };
            let water = kit.bobber.between(now - ago)?;
            jump(&hold, size, palm, water, height, share)
        }
        None if since < LATE => return None,
        _ => palm * hold.at(size),
    };
    Some(Held {
        role: Role::Catch,
        name: Arc::clone(&fish.kind),
        flops: Flops {
            way: Way::Caught,
            // The time of the catch is as good as any number.
            start: (now - since).subsec_micros() as u16,
        },
        place,
    })
}

/// Returns where a fish is after a share of its jump from the water into a hand.
fn jump(hold: &Hold, size: f32, palm: Affine3A, water: Vec3, height: f32, share: f32) -> Affine3A {
    let (_, to_turn, to) = (palm * hold.outside).to_scale_rotation_translation();
    // It looks up in the water, and its model is turned to the side.
    let turn = Quat::from_rotation_y(-FRAC_PI_2) * Quat::from_rotation_z(FRAC_PI_2);
    let from = water - turn * Vec3::from(hold.inside.translation) * size;
    // These are the slopes of the curves in the game.
    let forward = curve(share, [0.0, 1.0], [2.6667, 0.0]);
    let (low, up) = match share <= 0.5 {
        true => (from.z, curve(share * 2.0, [0.0, 1.0], [2.8667, 0.0])),
        false => (to.z, curve(share * 2.0 - 1.0, [1.0, 0.0], [0.0, -2.618])),
    };
    let place = from.lerp(to, forward).with_z(low.lerp(to.z + height, up));
    let hold = Hold {
        outside: Affine3A::from_rotation_translation(turn.slerp(to_turn, share), place),
        inside: hold.inside,
    };
    hold.at(size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fish_jumps_over_the_hand() {
        let hold = Hold {
            outside: Affine3A::from_translation(Vec3::Y),
            inside: Affine3A::IDENTITY,
        };
        let palm = Affine3A::from_translation(vec3(100.0, 0.0, 50.0));
        let place =
            |share| Vec3::from(jump(&hold, 1.0, palm, Vec3::ZERO, 150.0, share).translation);
        let is_near = |one: Vec3, other| assert!(one.abs_diff_eq(other, 1e-3), "{one}");
        is_near(place(0.0), Vec3::ZERO);
        assert!((place(0.5).z - 200.0).abs() < 1e-3);
        is_near(place(1.0), vec3(100.0, 1.0, 50.0));
        assert!(place(0.3).x > 30.0 && place(0.3).z > 100.0);
    }
}
