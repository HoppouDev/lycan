//! Decides which weather the map shows.
//!
//! Recordings don't have it yet, so it comes from the clock, as it does in the game.

use bevy::prelude::*;
use lycan_map::{Air, Change, DEW_GROUPS, Weather};
use lycan_render::{CurrentWeather, HasMist, Land};

use crate::playback::Playback;
use crate::recording::Opened;
use crate::settings::{Settings, WeatherChoice};

/// Is after how many frames that are blended into the last ones nothing is left of those.
const BLENDED: u32 = 96;

/// Is what the air looked like last, and whether the picture still has a part of what was before.
#[derive(Debug, Default, Resource)]
pub(crate) struct Outlook {
    air: Air,
    dew: [f32; DEW_GROUPS],
    /// Is how many frames still differ from the last ones.
    left: u32,
}

impl Outlook {
    /// Returns whether the map changes with the weather, even while nothing else moves on it.
    pub(crate) fn is_changing(&self) -> bool {
        self.left > 0
    }
}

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
    mut outlook: ResMut<Outlook>,
    (mut current, mut has_mist): (ResMut<CurrentWeather>, ResMut<HasMist>),
) {
    let (Some(weather), Some(opened)) = (land.weather(), opened) else {
        *outlook = Outlook::default();
        return;
    };
    let real = weather.at(opened.time(playback.moment.into()).since_epoch());
    let next = shown(settings.weather, weather, real);
    current.set_if_neq(CurrentWeather(next));
    let (air, dew) = (weather.air(&next), weather.dew(&next));
    let is_same_mist = !has_mist.set_if_neq(HasMist(settings.has_mist));
    let is_same_air = (outlook.air, outlook.dew) == (air, dew);
    outlook.left = match is_same_mist && is_same_air {
        true => outlook.left.saturating_sub(1),
        false => BLENDED,
    };
    (outlook.air, outlook.dew) = (air, dew);
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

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
