//! Knows who had what for fishing when.

use std::sync::Arc;
use std::time::Duration;

use bevy::platform::collections::HashMap;
use lycan_recording::gear::Gear;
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

/// Has what everyone has for fishing, which older recordings don't know.
#[derive(Debug, Default)]
pub(crate) struct Gears(HashMap<PlayerId, Kit>);

/// Is what somebody has for fishing.
#[derive(Debug, Default)]
pub(crate) struct Kit {
    /// Has the kinds of their rods.
    pub(crate) rods: Since<Arc<str>>,
    /// Says whether they want to have their rod in the hand.
    pub(crate) held: Since<bool>,
}

impl Gears {
    /// Adds what somebody has from a time on, which must not be earlier than the last one.
    pub(crate) fn add(&mut self, player: PlayerId, time: UnixTime, gear: Gear) {
        let kit = self.0.entry(player).or_default();
        match gear {
            Gear::Rod(kind) => kit.rods.add(time, kind),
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
