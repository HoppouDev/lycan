//! Knows who had what for fishing when.

use std::sync::Arc;
use std::time::Duration;

use bevy::math::{Vec3, VectorSpace};
use bevy::platform::collections::HashMap;
use lycan::session::INTERVAL;
use lycan_recording::gear::{Fish, Gear, Phase};
use lycan_recording::steps::SLOW;
use lycan_recording::{PlayerId, UnixTime};

/// Has values with the time since when each of them counts, the first one first.
#[derive(Debug)]
pub(crate) struct Since<T>(Vec<(UnixTime, T)>);

impl<T> Default for Since<T> {
    fn default() -> Self {
        Since(Vec::new())
    }
}

impl<T: PartialEq> Since<T> {
    /// Adds a value that counts from a time on, which must not be earlier than the last one.
    pub(crate) fn add(&mut self, time: UnixTime, value: T) {
        if self.0.last().is_none_or(|(_, last)| *last != value) {
            self.0.push((time, value));
        }
    }

    /// Returns the value that counts from the latest time on.
    pub(crate) fn last(&self) -> Option<&T> {
        self.0.last().map(|(_, value)| value)
    }

    /// Returns the value at a time since 1970 and how long it was there already, unless it is not known yet.
    pub(crate) fn at(&self, time: Duration) -> Option<(Duration, &T)> {
        let next = self
            .0
            .partition_point(|(since, _)| since.since_epoch() <= time);
        let (since, value) = &self.0[next.checked_sub(1)?];
        Some((time - since.since_epoch(), value))
    }

    /// Returns the value at a time since 1970, which is the first one before anything is known.
    pub(crate) fn near(&self, time: Duration) -> Option<&T> {
        let known = self.at(time).map(|(_, value)| value);
        known.or(self.0.first().map(|(_, value)| value))
    }
}

impl<T: VectorSpace<Scalar = f32>> Since<T> {
    /// Returns the value at a time since 1970, which moves in a line right before each change, or all the time in a slow game.
    pub(crate) fn between(&self, time: Duration) -> Option<T> {
        let next = self
            .0
            .partition_point(|(since, _)| since.since_epoch() <= time);
        let (begin, before) = self.0[next.checked_sub(1)?];
        let Some((since, after)) = self.0.get(next) else {
            return Some(before);
        };
        let passed = since.since(begin);
        // After more time than that, it stayed the same until the capture before the next one.
        let way = if passed <= SLOW { passed } else { INTERVAL };
        let left = since.since_epoch().saturating_sub(time);
        Some(before.lerp(*after, 1.0 - left.div_duration_f32(way).min(1.0)))
    }
}

/// Has what everyone has for fishing, which older recordings don't know.
#[derive(Debug, Default)]
pub(crate) struct Gears(HashMap<PlayerId, Kit>);

/// Is what somebody has for fishing.
#[derive(Debug, Default)]
pub(crate) struct Kit {
    /// Has the kinds of their rods.
    pub(crate) rods: Since<Arc<str>>,
    /// Has the kinds of their bobbers.
    pub(crate) bobbers: Since<Arc<str>>,
    /// Says whether the bobber is away from the rod.
    pub(crate) is_out: Since<bool>,
    /// Says how far they are with fishing.
    pub(crate) phase: Since<Phase>,
    /// Says whether a fish bites.
    pub(crate) bites: Since<bool>,
    /// Says whether they slide.
    pub(crate) slides: Since<bool>,
    /// Says whether they fly with a dandelion.
    pub(crate) flies: Since<bool>,
    /// Says whether they try on clothes in the shop.
    pub(crate) dresses: Since<bool>,
    /// Has where the bobber is while it is away, in inches with z up.
    pub(crate) bobber: Since<Vec3>,
    /// Has what they pulled out of the water.
    pub(crate) catches: Since<Option<Fish>>,
    /// Has what they show to others.
    pub(crate) shown: Since<Option<Fish>>,
    /// Says whether they want to have their rod in the hand.
    pub(crate) held: Since<bool>,
}

impl Gears {
    /// Adds what somebody has from a time on, which must not be earlier than the last one.
    pub(crate) fn add(&mut self, player: PlayerId, time: UnixTime, gear: Gear) {
        let kit = self.0.entry(player).or_default();
        match gear {
            Gear::Rod(kind) => kit.rods.add(time, kind),
            Gear::BobberSkin(kind) => kit.bobbers.add(time, kind),
            Gear::Phase(phase) => {
                kit.is_out.add(time, phase != Phase::Idle);
                kit.phase.add(time, phase);
            }
            Gear::Slides(slides) => kit.slides.add(time, slides),
            Gear::Flies(flies) => kit.flies.add(time, flies),
            Gear::Dresses(dresses) => kit.dresses.add(time, dresses),
            Gear::Bites(bites) => kit.bites.add(time, bites),
            Gear::Catch(fish) => kit.catches.add(time, fish),
            Gear::Shown(fish) => kit.shown.add(time, fish),
            Gear::Bobber(place) => kit.bobber.add(time, place),
        }
    }

    /// Notes whether somebody wants to have their rod in the hand, which only their animations tell.
    pub(super) fn hold(&mut self, player: PlayerId, time: UnixTime, is_held: bool) {
        self.0.entry(player).or_default().held.add(time, is_held);
    }

    /// Returns what somebody has, if anything is known about it.
    pub(crate) fn kit(&self, player: PlayerId) -> Option<&Kit> {
        self.0.get(&player)
    }
}
