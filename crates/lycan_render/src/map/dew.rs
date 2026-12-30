//! Lets drops of dew grow on the map after rain, until they shrink again or someone touches them.

use bevy::prelude::*;
use lycan_map::Dewdrop;

use super::CurrentWeather;
use super::land::Land;

/// Are the drops of dew that someone touched since the last rain.
#[derive(Clone, Debug, Default, PartialEq, Resource)]
pub struct Touched(pub Vec<Touch>);

/// Is a drop that flies to whoever touched it, and then is gone.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Touch {
    /// Is its number in the weather of the map.
    pub drop: usize,
    /// Is which share of its way it has flown, up to 1.
    pub share: f32,
    /// Is where it flies to, in inches with z up.
    pub to: Vec3,
}

impl Touch {
    /// Returns which share of the way it is away from where it was, and how wide it is by then.
    fn flown(&self) -> (f32, f32) {
        let share = self.share;
        let way = share * share * (0.462 + 0.538 * share);
        // It swells before it shrinks.
        let width = 1.0 + share * (2.84 + share * (4.84 * share - 8.68));
        (way, width)
    }
}

/// Is a drop of dew.
#[derive(Clone, Component, Copy, Debug)]
pub(super) struct Drop {
    number: usize,
    /// Is where it grows.
    place: Vec3,
    /// Is its largest size.
    scale: Vec3,
    /// Is which of the groups it belongs to, whose drops all have the same size.
    group: usize,
}

impl Drop {
    /// Returns what lets the drop with this number grow.
    pub(super) fn new(number: usize, drop: &Dewdrop) -> Self {
        Drop {
            number,
            place: drop.placement.place,
            scale: drop.placement.scale,
            group: drop.group,
        }
    }
}

/// Gives all drops the size that they have in this weather.
pub(super) fn follow(
    land: Res<Land>,
    weather: Res<CurrentWeather>,
    touched: Res<Touched>,
    mut drops: Query<(&Drop, &mut Transform, &mut Visibility)>,
) {
    let Some(known) = land.weather() else { return };
    let sizes = known.dew(&weather.0);
    for (drop, mut place, mut visibility) in &mut drops {
        let mut size = sizes[drop.group];
        let mut next = drop.place;
        let mut width = 1.0;
        if let Some(touch) = touched.0.iter().find(|touch| touch.drop == drop.number) {
            let (way, swollen) = touch.flown();
            next = drop.place.lerp(touch.to, way);
            width = swollen;
            size *= if touch.share < 1.0 { 1.0 } else { 0.0 };
        }
        // Nothing can be drawn without any size.
        visibility.set_if_neq(match size > 0.0 {
            true => Visibility::Inherited,
            false => Visibility::Hidden,
        });
        let scale = drop.scale * size * vec3(width, width, 1.0);
        if size > 0.0 && (place.scale != scale || place.translation != next) {
            place.scale = scale;
            place.translation = next;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_touched_drop_swells_and_vanishes_at_its_end() {
        let flown = |share| {
            let to = Vec3::ZERO;
            Touch { drop: 0, share, to }.flown()
        };
        assert_eq!(flown(0.0), (0.0, 1.0));
        let (way, width) = flown(1.0);
        assert!((way - 1.0).abs() < 1e-6 && width.abs() < 1e-5);
        assert!(flown(0.2).1 > 1.1 && flown(0.2).0 < 0.05);
    }
}
