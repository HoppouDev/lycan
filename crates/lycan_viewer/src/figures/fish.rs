//! Lets fish jump out of the water into the hands of people, who also show them to others.

use std::f32::consts::FRAC_PI_2;
use std::sync::Arc;
use std::time::Duration;

use bevy::math::Affine3A;
use bevy::prelude::*;
use lycan_map::Hold;
use lycan_recording::gear::Fish;
use lycan_render::{Cast, Flops, Way};

use super::act::Act;
use super::gear::{Glitter, Held, Role, curve};
use crate::recording::Kit;

/// Is after how much time every fish is in the hand, even if its jump is not known.
const LATE: Duration = Duration::from_secs(2);
/// Is after how much time a fish is shown that a hand should have taken out by then.
const PATIENCE: Duration = Duration::from_secs(1);
/// Is the longest that it takes to put away a fish that was shown.
const PUTTING_AWAY: Duration = Duration::from_secs(1);
/// Is how long a fish takes to vanish.
const VANISHING: Duration = Duration::from_millis(200);
/// Is how high a fish jumps over the hand in inches, and how many times higher a large one does.
const HEIGHT: f32 = 150.0;
const LARGER: f32 = 1.9;

/// Is how long a shiny fish looks like any other after its animation shows it, and once more for special sizes.
const HIDDEN: Duration = Duration::from_millis(1500);
/// Is how long it takes from then on until it shines.
const REVEALING: Duration = Duration::from_millis(500);
/// Is after how much time it shines, even if its animation is not known.
const SURELY: Duration = Duration::from_secs(7);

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
    let shines = fish.is_shiny.then(|| shines_from(act, now, since, size));
    size *= left(act, now, since);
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
    Some(held(
        Role::Catch,
        fish,
        Way::Caught,
        [now, now - since],
        shines,
        place,
    ))
}

/// Returns the fish that somebody shows to others, which stays until their animation puts it away.
pub(super) fn shown(
    kit: &Kit,
    act: &Act,
    now: Duration,
    cast: &Cast,
    palm: Affine3A,
) -> Option<Held> {
    let (mut since, mut fish) = kit.shown.at(now)?;
    let mut share = 1.0;
    if fish.is_none() {
        if since > PUTTING_AWAY {
            return None;
        }
        share = left(act, now, since);
        let end = now.checked_sub(since + Duration::from_nanos(1))?;
        (since, fish) = kit.shown.at(end)?;
        since = now - (end - since);
    }
    let fish = fish.as_ref()?;
    let known = cast.catch(&fish.kind)?;
    let size = known.size(fish.length);
    let (hold, is_large) = known.shown(size);
    let is_there =
        is_large || since > PATIENCE || act.last_within(&["show_off_spawn"], now, since).is_some();
    if !is_there || share <= 0.0 {
        return None;
    }
    let way = if is_large { Way::Large } else { Way::Small };
    let shines = fish.is_shiny.then(|| now - since - REVEALING);
    let place = palm * hold.at(size * share);
    Some(held(
        Role::Shown,
        fish,
        way,
        [now, now - since],
        shines,
        place,
    ))
}

/// Returns how much is left of the size of a fish that an animation puts away.
fn left(act: &Act, now: Duration, since: Duration) -> f32 {
    let last = act.last_within(&["fish_destroy"], now, since);
    last.map_or(1.0, |(ago, _)| 1.0 - ago.div_duration_f32(VANISHING))
}

/// Returns a fish that somebody has `now` and since `begin`, and that begins to shine at a time.
fn held(
    role: Role,
    fish: &Fish,
    way: Way,
    [now, begin]: [Duration; 2],
    shines: Option<Duration>,
    place: Affine3A,
) -> Held {
    Held {
        role,
        name: Arc::clone(&fish.kind),
        flops: Flops {
            way,
            // The time is as good as any number.
            start: begin.subsec_micros() as u16,
            shine: shines.map_or(0, |from| shine(now.saturating_sub(from))),
        },
        glitter: Glitter(shines.filter(|from| *from < now)),
        place,
    }
}

/// Returns when a caught fish of this size begins to shine, which may be later than now.
fn shines_from(act: &Act, now: Duration, since: Duration, size: f32) -> Duration {
    let Some((ago, _)) = act.last_within(&["fish_catch_fx_start"], now, since) else {
        return now - since + SURELY;
    };
    // Very small and very large ones first get an effect for that.
    let is_special = !(0.85..1.1).contains(&size);
    now - ago + HIDDEN * if is_special { 2 } else { 1 }
}

/// Returns how much a fish shines after some time, from 0 to 255.
fn shine(age: Duration) -> u8 {
    let share = age.div_duration_f32(REVEALING).min(1.0);
    ((share * FRAC_PI_2).sin() * 255.0) as u8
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
    fn a_shiny_fish_starts_to_shine() {
        let after = |millis| shine(Duration::from_millis(millis));
        assert_eq!([0, 500, 9000].map(after), [0, 255, 255]);
        assert!((100..255).contains(&after(250)));
    }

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
