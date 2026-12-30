//! Knows the weather of a map, and when the game shows which one.

mod air;
mod clock;
mod found;

use std::f32::consts::PI;
use std::time::Duration;

use glam::Vec3;

pub use self::air::{Air, Distance, Mist};
use self::clock::Clock;
pub(crate) use self::found::Found;
use crate::shape::Placement;

/// Is how long each weather stays and how long a change takes, if the scene doesn't say it.
const MINUTES: f32 = 10.0;
const CHANGE_TIME: f32 = 5.0;
/// Is after which share of a change it starts to rain.
const RAIN_DELAY: f32 = 0.7;
/// Is how many seconds it takes until all rain falls.
const RAIN_START: f32 = 20.0;
/// Is how much longer than a change it takes until no rain falls.
const RAIN_END: f32 = 1.1;

/// Is how many groups of drops of dew there are, which grow one after the other.
pub const DEW_GROUPS: usize = 10;
/// Is how many seconds each group begins after the one before.
const DEW_DELAY: f32 = 0.5;
/// Is how many seconds dew is there, and how many of them it takes to grow and to shrink.
const DEW_TIME: f32 = 300.0;
const DEW_START: f32 = 10.0;
const DEW_END: f32 = 30.0;

/// Has all weathers of a map. The first one is there when nothing else is known.
#[derive(Clone, Debug, PartialEq)]
pub struct Weather<T = usize> {
    kinds: Vec<Preset>,
    clock: Clock,
    /// Is how many seconds a change takes.
    change_time: f32,
    /// Are the lowest and the highest corner of the haze that shows the rays of the sun.
    pub mist: Option<[Vec3; 2]>,
    /// Is how blurred the sky is in the haze where that starts, and where it hides everything.
    pub blur: Option<[f32; 2]>,
    /// Are the clouds, if the map can have any.
    pub clouds: Option<Clouds<T>>,
    /// Is the rain, if the map can have any.
    pub rain: Option<Rain<T>>,
    /// Are drops that grow on the map after rain, with their full size.
    pub dew: Vec<Dewdrop>,
}

/// Is a drop of dew.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dewdrop {
    /// Is where it is, with its full size.
    pub placement: Placement,
    /// Is which of the groups it belongs to, whose drops all have the same size.
    pub group: usize,
    /// Is its middle in inches.
    pub middle: Vec3,
    /// Is how close feet or a head have to be to its middle to touch it, in inches.
    pub reach: f32,
}

/// Is a weather with its name.
#[derive(Clone, Debug, PartialEq)]
struct Preset {
    name: String,
    air: Air,
}

/// Has the picture and the place of clouds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clouds<T = usize> {
    /// Is the number of their texture.
    pub picture: T,
    /// Is what they are spread around.
    pub middle: Vec3,
}

/// Has the pictures of rain, and where it drips.
#[derive(Clone, Debug, PartialEq)]
pub struct Rain<T = usize> {
    /// Is the number of the texture of a drop.
    pub drop: T,
    /// Is the texture of what a drop leaves where it ends, with 36 pictures in columns of eight.
    pub splash: Option<T>,
    /// Is the texture of rings on the water.
    pub ripple: Option<T>,
    /// Are places from which more drops fall.
    pub drips: Vec<Vec3>,
}

/// Says which weather there is, and which one it comes from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Change {
    /// Is the number of the weather before.
    pub from: usize,
    /// Is the number of the current weather.
    pub to: usize,
    /// Is for how long it is the current one.
    pub since: Duration,
}

impl<T> Weather<T> {
    /// Creates weather that nothing on a map shows yet, or nothing without any kind.
    ///
    /// Each kind has a name, and all are equally likely.
    pub fn new(kinds: impl IntoIterator<Item = (String, Air)>) -> Option<Self> {
        let kinds = kinds.into_iter().map(|(name, air)| Preset { name, air });
        let kinds: Vec<Preset> = kinds.collect();
        Some(Weather {
            clock: Clock::new(MINUTES, vec![1.0; kinds.len()])?,
            kinds,
            change_time: CHANGE_TIME,
            mist: None,
            blur: None,
            clouds: None,
            rain: None,
            dew: Vec::new(),
        })
    }

    /// Returns the number of the weather with this name.
    pub fn find(&self, name: &str) -> Option<usize> {
        self.kinds.iter().position(|kind| kind.name == name)
    }

    /// Returns the weather that the game has at a time, from the time since 1970.
    pub fn at(&self, since_epoch: Duration) -> Change {
        let (from, to, since) = self.clock.at(since_epoch);
        Change { from, to, since }
    }

    /// Returns what one sees of a weather. Numbers that no weather has stand for the first one.
    pub fn air(&self, change: &Change) -> Air {
        let [before, now] = [change.from, change.to].map(|kind| self.kind(kind));
        let since = change.since.as_secs_f32();
        let share = eased(since / self.change_time, 0.0);
        let share_of_rain = if now.rain > 0.0 {
            (since - self.change_time * RAIN_DELAY) / RAIN_START
        } else {
            since / (self.change_time * RAIN_END)
        };
        let rain = before.rain + (now.rain - before.rain) * eased(share_of_rain, PI);
        Air {
            rain,
            ..before.blend(&now, share)
        }
    }

    /// Returns the size of each group of drops of dew from 0 to 1, which grow when rain ends.
    pub fn dew(&self, change: &Change) -> [f32; DEW_GROUPS] {
        let has_rained = self.kind(change.from).rain > 0.0 && self.kind(change.to).rain <= 0.0;
        if !has_rained {
            return [0.0; DEW_GROUPS];
        }
        let since = change.since.as_secs_f32();
        std::array::from_fn(|group| {
            let age = since - group as f32 * DEW_DELAY;
            let left = (DEW_TIME - age) / DEW_END;
            eased(age / DEW_START, 0.0).min(eased(left, 0.0))
        })
    }

    /// Returns the values of a weather that has been there for a while.
    fn kind(&self, number: usize) -> Air {
        let kind = self.kinds.get(number).or(self.kinds.first());
        kind.map_or_else(Air::default, |kind| kind.air)
    }

    /// Gives the textures other numbers, and leaves out what lacks its texture.
    pub(crate) fn with<U>(self, mut find: impl FnMut(&T) -> Option<U>) -> Weather<U> {
        let clouds = self.clouds.and_then(|clouds| {
            Some(Clouds {
                picture: find(&clouds.picture)?,
                middle: clouds.middle,
            })
        });
        let rain = self.rain.and_then(|rain| {
            Some(Rain {
                drop: find(&rain.drop)?,
                splash: rain.splash.as_ref().and_then(&mut find),
                ripple: rain.ripple.as_ref().and_then(&mut find),
                drips: rain.drips,
            })
        });
        Weather {
            kinds: self.kinds,
            clock: self.clock,
            change_time: self.change_time,
            mist: self.mist,
            blur: self.blur,
            clouds,
            rain,
            dew: self.dew,
        }
    }
}

/// Follows the curves with which the game changes the weather, from 0 to 1.
///
/// They start flat and end with this slope.
fn eased(share: f32, slope: f32) -> f32 {
    let share = share.clamp(0.0, 1.0);
    let value = share * share * (share * (slope - 2.0) + 3.0 - slope);
    value.clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn weather() -> Weather {
        let kind = |name: &str, clouds, rain| {
            let air = Air {
                clouds,
                rain,
                ..Air::default()
            };
            (name.to_owned(), air)
        };
        Weather::new([kind("clear", 0.0, 0.0), kind("rain", 50.0, 500.0)]).unwrap()
    }

    fn change(from: usize, to: usize, seconds: f32) -> Change {
        let since = Duration::from_secs_f32(seconds);
        Change { from, to, since }
    }

    #[test]
    fn rain_starts_later_than_clouds() {
        let weather = weather();
        let air = |seconds| weather.air(&change(0, 1, seconds));
        assert_eq!((air(0.0).clouds, air(0.0).rain), (0.0, 0.0));
        assert_eq!((air(2.5).clouds, air(2.5).rain), (25.0, 0.0));
        // Half of the time is a share of 3/8 minus the slope through 8.
        let half = 500.0 * (0.5 - PI / 8.0);
        assert!((air(13.5).rain - half).abs() < 0.01, "{}", air(13.5).rain);
        assert_eq!((air(60.0).clouds, air(60.0).rain), (50.0, 500.0));
    }

    #[test]
    fn rain_ends_and_leaves_dew() {
        let weather = weather();
        assert_eq!(weather.air(&change(1, 0, 5.5)).rain, 0.0);
        assert!(weather.air(&change(1, 0, 5.0)).rain > 0.0);
        let dew = |from, to, seconds| weather.dew(&change(from, to, seconds));
        let growing = dew(1, 0, 5.0);
        assert_eq!(growing[0], 0.5);
        assert!(growing.is_sorted_by(|one, next| one > next), "{growing:?}");
        assert_eq!(dew(1, 0, 100.0), [1.0; DEW_GROUPS]);
        assert_eq!(dew(1, 0, 285.0)[0], 0.5);
        for none in [dew(1, 0, 305.0), dew(0, 1, 100.0), dew(1, 1, 100.0)] {
            assert_eq!(none, [0.0; DEW_GROUPS]);
        }
    }

    #[test]
    fn unknown_numbers_stand_for_the_first_weather() {
        let weather = weather();
        assert_eq!(weather.find("rain"), Some(1));
        assert_eq!(weather.find("snow"), None);
        let air = weather.air(&change(9, 9, 60.0));
        assert_eq!(air, weather.air(&Change::default()));
    }
}
