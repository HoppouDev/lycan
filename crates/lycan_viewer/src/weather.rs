//! Decides which weather the map shows.
//!
//! Recordings don't have it yet, so it comes from the clock, as it does in the game.

use bevy::prelude::*;
use lycan_map::{Change, Weather};
use lycan_render::{CurrentWeather, HasMist, Land};

use crate::playback::Playback;
use crate::recording::Opened;
use crate::settings::{Settings, WeatherChoice};

/// Returns the weather that the user picked, or the one of the game, which is `real`.
fn shown(choice: WeatherChoice, weather: &Weather, real: Change) -> Change {
    let picked = choice.name().and_then(|name| weather.find(name));
    // With a slow change as in the game, a button would first show what was picked before it.
    picked.map_or(real, |kind| Change {
        from: kind,
        to: kind,
        ..default()
    })
}

/// Lets the map have the weather of the shown moment, or the one that the user picked.
pub(crate) fn follow(
    land: Res<Land>,
    settings: Res<Settings>,
    opened: Option<Res<Opened>>,
    playback: Res<Playback>,
    (mut current, mut has_mist): (ResMut<CurrentWeather>, ResMut<HasMist>),
) {
    let (Some(weather), Some(opened)) = (land.weather(), opened) else {
        return;
    };
    let real = weather.at(opened.time(playback.moment.into()).since_epoch());
    let next = shown(settings.weather, weather, real);
    current.set_if_neq(CurrentWeather(next));
    has_mist.set_if_neq(HasMist(settings.has_mist));
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use lycan_map::Air;

    use super::*;

    #[test]
    fn a_picked_weather_is_there_at_once() {
        let kinds = [("clear", 0.0), ("rain", 1.0), ("fog", 2.0)];
        let airs = kinds.map(|(name, clouds)| {
            (
                name.to_owned(),
                Air {
                    clouds,
                    ..default()
                },
            )
        });
        let weather = Weather::new(airs).unwrap();
        // The game has only begun to go over from fog to rain.
        let real = Change {
            from: 2,
            to: 1,
            since: Duration::from_secs(1),
        };
        let clouds = |choice| weather.air(&shown(choice, &weather, real)).clouds;
        assert_eq!(clouds(WeatherChoice::Clear), 0.0);
        assert_eq!(clouds(WeatherChoice::Rain), 1.0);
        assert_eq!(clouds(WeatherChoice::Fog), 2.0);
        assert_eq!(shown(WeatherChoice::Real, &weather, real), real);
    }
}
