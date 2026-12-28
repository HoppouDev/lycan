//! Decides which weather the map shows.
//!
//! Recordings don't have it yet, so it comes from the clock, as it does in the game.

use std::time::Duration;

use bevy::prelude::*;
use lycan_map::{Air, Change, DEW_GROUPS, Weather};
use lycan_render::{CurrentWeather, HasMist, Land};

use crate::playback::Playback;
use crate::recording::Opened;
use crate::settings::{Settings, WeatherChoice};

/// Is after how long nobody can see any more which weather was there before a change.
///
/// Rain takes the longest to begin.
const SETTLED: Duration = Duration::from_secs(30);
/// Is after how many frames that are blended into the last ones nothing is left of those.
const BLENDED: u32 = 96;

/// Is how the user changed the weather, and whether the map still shows a part of the last one.
#[derive(Debug, Default, Resource)]
pub(crate) struct Outlook {
    /// Is missing until there is a map with weather.
    picked: Option<Picked>,
    air: Air,
    dew: [f32; DEW_GROUPS],
    /// Is how many frames still differ from the last ones.
    left: u32,
}

/// Is the last choice of the user.
#[derive(Clone, Copy, Debug)]
struct Picked {
    choice: WeatherChoice,
    /// Is the number of the weather before.
    from: usize,
    since: Duration,
}

impl Outlook {
    /// Returns whether the map changes with the weather, even while nothing else moves on it.
    pub(crate) fn is_changing(&self) -> bool {
        self.left > 0
    }

    /// Returns the weather to show after this time, when the game has the one in `real`.
    fn next(
        &mut self,
        choice: WeatherChoice,
        weather: &Weather,
        real: Change,
        shown: Change,
        passed: Duration,
    ) -> Change {
        let to = choice.name().and_then(|name| weather.find(name));
        let to = to.unwrap_or(real.to);
        let picked = match self.picked {
            Some(picked) if picked.choice == choice => Picked {
                since: picked.since + passed,
                ..picked
            },
            Some(_) => Picked {
                choice,
                from: shown.to,
                since: Duration::ZERO,
            },
            // A map that appears has had its weather for long.
            None => Picked {
                choice,
                from: to,
                since: SETTLED,
            },
        };
        self.picked = Some(picked);
        let is_over = picked.from == to || picked.since >= SETTLED.min(real.since);
        match choice {
            WeatherChoice::Real if is_over => real,
            _ => Change {
                from: picked.from,
                to,
                since: picked.since,
            },
        }
    }
}

/// Lets the map have the weather of the shown moment, or the one that the user picked.
pub(crate) fn follow(
    land: Res<Land>,
    settings: Res<Settings>,
    opened: Option<Res<Opened>>,
    playback: Res<Playback>,
    time: Res<Time<Real>>,
    mut outlook: ResMut<Outlook>,
    (mut current, mut has_mist): (ResMut<CurrentWeather>, ResMut<HasMist>),
) {
    let (Some(weather), Some(opened)) = (land.weather(), opened) else {
        *outlook = Outlook::default();
        return;
    };
    let real = weather.at(opened.time(playback.moment.into()).since_epoch());
    let next = outlook.next(settings.weather, weather, real, current.0, time.delta());
    // A change starts with the air of the weather before, so the air alone would not wake a view that rests.
    let is_same_kind = (current.0.from, current.0.to) == (next.from, next.to);
    current.set_if_neq(CurrentWeather(next));
    let (air, dew) = (weather.air(&next), weather.dew(&next));
    let is_same_mist = !has_mist.set_if_neq(HasMist(settings.has_mist));
    let is_same_air = (outlook.air, outlook.dew) == (air, dew);
    outlook.left = match is_same_kind && is_same_mist && is_same_air {
        true => outlook.left.saturating_sub(1),
        false => BLENDED,
    };
    (outlook.air, outlook.dew) = (air, dew);
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: Duration = Duration::from_secs(1);

    /// Has the weathers with the numbers 0, 1 and 2.
    fn weather() -> Weather {
        let kinds = ["clear", "rain", "fog"].map(|name| (name.to_owned(), Air::default()));
        Weather::new(kinds).unwrap()
    }

    fn change(from: usize, to: usize, seconds: u64) -> Change {
        let since = Duration::from_secs(seconds);
        Change { from, to, since }
    }

    #[test]
    fn real_weather_is_that_of_the_game() {
        let real = change(2, 1, 3);
        let mut outlook = Outlook::default();
        for _ in 0..3 {
            let shown = Change::default();
            let next = outlook.next(WeatherChoice::Real, &weather(), real, shown, SECOND);
            assert_eq!(next, real);
        }
    }

    #[test]
    fn a_choice_starts_without_a_change_and_the_next_one_blends_over() {
        let (weather, real) = (weather(), change(2, 0, 100));
        let mut outlook = Outlook::default();
        let mut shown = Change::default();
        let mut pick = |choice, passed| {
            shown = outlook.next(choice, &weather, real, shown, passed);
            shown
        };
        assert_eq!(pick(WeatherChoice::Rain, SECOND), change(1, 1, 30));
        assert_eq!(pick(WeatherChoice::Fog, SECOND), change(1, 2, 0));
        assert_eq!(pick(WeatherChoice::Fog, SECOND * 2), change(1, 2, 2));
        // The way back to the weather of the game takes as long.
        assert_eq!(pick(WeatherChoice::Real, SECOND), change(2, 0, 0));
        assert_eq!(pick(WeatherChoice::Real, SECOND * 5), change(2, 0, 5));
        assert_eq!(pick(WeatherChoice::Real, SETTLED), real);
    }
}
