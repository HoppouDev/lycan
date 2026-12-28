//! Lets drops of dew grow on the map after rain, and shrink again.

use bevy::prelude::*;
use lycan_map::DEW_GROUPS;

use super::CurrentWeather;
use super::land::Land;

/// Is a drop of dew.
#[derive(Clone, Component, Copy, Debug)]
pub(super) struct Drop {
    /// Is its largest size.
    scale: Vec3,
    /// Is which of the groups it belongs to, whose drops all have the same size.
    group: usize,
}

impl Drop {
    /// Returns the drop with this number, which is this large at most.
    pub(super) fn new(number: usize, scale: Vec3) -> Self {
        // Neighbors have numbers that are close, but should not grow together.
        let group = number * 7 % DEW_GROUPS;
        Drop { scale, group }
    }
}

/// Gives all drops the size that they have in this weather.
pub(super) fn follow(
    land: Res<Land>,
    weather: Res<CurrentWeather>,
    mut drops: Query<(&Drop, &mut Transform, &mut Visibility)>,
) {
    let Some(known) = land.weather() else { return };
    let sizes = known.dew(&weather.0);
    for (drop, mut place, mut visibility) in &mut drops {
        let size = sizes[drop.group];
        // Nothing can be drawn without any size.
        visibility.set_if_neq(match size > 0.0 {
            true => Visibility::Inherited,
            false => Visibility::Hidden,
        });
        if size > 0.0 && place.scale != drop.scale * size {
            place.scale = drop.scale * size;
        }
    }
}
