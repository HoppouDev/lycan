//! Finds out which drops of dew people have touched since the last rain.
//!
//! No recording has them, so this follows from where everyone went.

use std::time::Duration;

use bevy::math::Affine3A;
use bevy::prelude::*;
use lycan_map::{Change, DEW_GROUPS, Dewdrop, Weather};
use lycan_recording::{METERS, MapId, PlayerId, UnixTime};
use lycan_render::{CurrentWeather, Effect, EffectKind, Land, Touch, Touched};

use super::HEAD;
use super::wake::on_map;
use crate::playback::{Playback, everyone, someone};
use crate::recording::Opened;

/// Is the time between two looks at where everyone is, in which nobody gets past a drop.
const STEP: Duration = Duration::from_millis(50);
/// Is how long a drop flies until it bursts.
const FLIGHT: Duration = Duration::from_millis(250);

/// Remembers who touched which drop.
#[derive(Debug, Default, Resource)]
pub(crate) struct Dew {
    /// Is what is shown, by when it begins and its map.
    of: Option<(UnixTime, MapId)>,
    /// Is when the last rain ended, as the time since 1970.
    begin: Duration,
    /// Is up to when it is known who touched what.
    until: Duration,
    sips: Vec<Sip>,
    /// Are the drops that burst at the shown moment.
    pub(super) bursts: Vec<Effect>,
}

/// Is a drop that somebody touched.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Sip {
    /// Is the time since 1970.
    at: Duration,
    drop: usize,
    player: PlayerId,
    /// Is where they were, and how far above that the drop goes, in inches with z up.
    place: Vec3,
    height: f32,
}

/// Lets drops of dew go to those who touch them.
pub(crate) fn drink(
    playback: Res<Playback>,
    opened: Option<Res<Opened>>,
    (land, weather): (Res<Land>, Res<CurrentWeather>),
    mut dew: ResMut<Dew>,
    mut touched: ResMut<Touched>,
) {
    let known = land.weather().zip(opened);
    let known = known.filter(|(known, _)| known.dew(&weather.0) != [0.0; DEW_GROUPS]);
    let Some((known, opened)) = known else {
        dew.bursts.clear();
        touched.set_if_neq(Touched::default());
        return;
    };
    let start = opened.begin.since_epoch();
    let now = start + playback.moment;
    dew.go_to(now, known, weather.0, &opened);
    let to = |sip: &Sip, at: Duration| {
        let found = someone(&opened, at.saturating_sub(start), sip.player);
        let place = found.map_or(sip.place, |found| on_map(found.place));
        place + Vec3::Z * sip.height
    };
    let gone = dew.sips.iter().filter(|sip| sip.at <= now);
    let touches = gone.clone().map(|sip| {
        let share = (now - sip.at).div_duration_f32(FLIGHT).min(1.0);
        Touch {
            drop: sip.drop,
            share,
            // Nobody sees where it would be afterwards.
            to: if share < 1.0 {
                to(sip, now)
            } else {
                Vec3::ZERO
            },
        }
    });
    let next = Touched(touches.collect());
    let bursts = gone.filter_map(|sip| {
        let begin = sip.at + FLIGHT;
        let age = now.checked_sub(begin)?.as_secs_f32();
        (age < EffectKind::Burst.lasts()).then(|| Effect {
            kind: EffectKind::Burst,
            place: Affine3A::from_translation(to(sip, begin)),
            begin,
            seed: sip.drop as u32,
        })
    });
    let bursts = bursts.collect();
    dew.bursts = bursts;
    touched.set_if_neq(next);
}

impl Dew {
    /// Finds out who touched what until a time since 1970.
    fn go_to(&mut self, now: Duration, known: &Weather, weather: Change, opened: &Opened) {
        let begin = now.saturating_sub(weather.since);
        let first = begin.max(opened.begin.since_epoch());
        let of = Some((opened.begin, opened.map));
        // Going back needs nothing, because what comes later stays known.
        if self.of != of || self.begin.abs_diff(begin) > STEP {
            *self = Dew {
                of,
                begin,
                until: first,
                ..Dew::default()
            };
        }
        while self.until + STEP <= now {
            self.until += STEP;
            let since = self.until.saturating_sub(begin);
            let sizes = known.dew(&Change { since, ..weather });
            let moment = self.until.saturating_sub(opened.begin.since_epoch());
            for someone in everyone(opened, moment) {
                let place = on_map(someone.place);
                let is_there = |number: usize, drop: &Dewdrop| {
                    sizes[drop.group] > 0.0 && self.sips.iter().all(|sip| sip.drop != number)
                };
                if let Some((drop, height)) = nearest(&known.dew, is_there, place) {
                    self.sips.push(Sip {
                        at: self.until,
                        drop,
                        player: someone.player,
                        place,
                        height,
                    });
                }
            }
        }
    }
}

/// Returns the nearest drop that somebody at a place touches, and how high above their feet they do.
fn nearest(
    drops: &[Dewdrop],
    is_there: impl Fn(usize, &Dewdrop) -> bool,
    feet: Vec3,
) -> Option<(usize, f32)> {
    let touches = drops.iter().enumerate().filter_map(|(number, drop)| {
        let [low, high] = [0.0, HEAD / METERS].map(|height| {
            let place = feet + Vec3::Z * height;
            (place.distance(drop.middle), height)
        });
        let (distance, height) = if high.0 < low.0 { high } else { low };
        let is_touched = distance <= drop.reach && is_there(number, drop);
        is_touched.then_some((distance, number, height))
    });
    let nearest = touches.min_by(|(one, ..), (other, ..)| one.total_cmp(other));
    nearest.map(|(_, number, height)| (number, height))
}

#[cfg(test)]
mod tests {
    use lycan_map::Placement;

    use super::*;

    fn drop(place: Vec3) -> Dewdrop {
        Dewdrop {
            placement: Placement {
                shape: 0,
                place,
                turn: Quat::IDENTITY,
                scale: Vec3::ONE,
                object: None,
                is_outside: false,
                casts_shadow: false,
            },
            group: 0,
            middle: place,
            reach: 15.0,
        }
    }

    #[test]
    fn people_touch_drops_with_feet_and_head() {
        let head = HEAD / METERS;
        let drops = [vec3(12.0, 0.0, 0.0), vec3(5.0, 0.0, head)].map(drop);
        let all = |_: usize, _: &Dewdrop| true;
        assert_eq!(nearest(&drops, all, Vec3::ZERO), Some((1, head)));
        assert_eq!(
            nearest(&drops, |number, _| number == 0, Vec3::ZERO),
            Some((0, 0.0))
        );
        // The middle of someone touches nothing.
        assert_eq!(nearest(&drops, all, Vec3::Z * -head / 2.0), None);
        assert_eq!(nearest(&drops, all, Vec3::X * 40.0), None);
    }
}
