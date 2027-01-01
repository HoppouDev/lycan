//! Holds everything that the panels can change.

use std::ops::{Range, RangeInclusive};
use std::time::Duration;

use bevy::prelude::*;
use lycan_recording::Moment;
use lycan_render::{Look, Shadows};
use serde::{Deserialize, Serialize};

/// Are the least and the most time that [`Settings::least`] can have.
pub(crate) const LEAST: RangeInclusive<f32> = 0.05..=300.0;

/// Is where the camera is.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum Viewpoint {
    /// Stays where the mouse moves it.
    #[default]
    Free,
    /// Keeps its distance to the person who was chosen last.
    Follow,
    /// Is in the eyes of that person.
    Eyes,
}

/// Is the size of a saved picture.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum PictureSize {
    /// Is as large as the view.
    View,
    /// Is 3840 pixels wide.
    #[default]
    Uhd,
    /// Is 7680 pixels wide.
    Uhd2,
}

/// Is the weather on the map.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum WeatherChoice {
    /// Is the one that the game had at the shown moment.
    #[default]
    Real,
    /// Is a blue sky.
    Clear,
    /// Is rain below clouds.
    Rain,
    /// Is thick mist below clouds.
    Fog,
}

impl WeatherChoice {
    /// Returns what the game calls it, if it is always the same.
    pub(crate) fn name(self) -> Option<&'static str> {
        match self {
            WeatherChoice::Real => None,
            WeatherChoice::Clear => Some("clear"),
            WeatherChoice::Rain => Some("rain"),
            WeatherChoice::Fog => Some("fog"),
        }
    }
}

/// Is how sharp the textures of the map and of characters are.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) enum TextureQuality {
    /// Leaves more memory of the graphics card to the game.
    Low,
    #[default]
    Medium,
    /// Is everything that the game has.
    High,
}

impl TextureQuality {
    /// Returns the most pixels on a side of a texture, for the map and for characters.
    ///
    /// Bodies and faces fill whole textures, while those of the map repeat.
    pub(crate) fn most(self) -> [u32; 2] {
        match self {
            TextureQuality::Low => [512, 1024],
            TextureQuality::Medium => [1024, 2048],
            TextureQuality::High => [4096, 4096],
        }
    }
}

/// Is how many pixels of the view are drawn, before the rest is blended from them.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) enum Resolution {
    #[default]
    Full,
    ThreeQuarters,
    /// Lets weak graphics cards draw a quarter of all pixels.
    Half,
}

impl Resolution {
    /// Returns how many pixels to draw for a view of this size, or nothing for all of them.
    pub(crate) fn of(self, size: UVec2) -> Option<UVec2> {
        match self {
            Resolution::Full => None,
            Resolution::ThreeQuarters => Some((size * 3).map(|side| side.div_ceil(4))),
            Resolution::Half => Some(size.map(|side| side.div_ceil(2))),
        }
    }
}

/// Says what to show and how.
#[derive(Clone, Debug, PartialEq, Resource)]
pub(crate) struct Settings {
    pub(crate) look: Look,
    pub(crate) detail: Detail,
    /// Is how many voxels time spreads in each direction.
    pub(crate) reach: usize,
    /// Is the least time that shows, in seconds for a cubic meter.
    pub(crate) least: f32,
    /// Is the part of the recording that voxels show.
    pub(crate) time: Range<Moment>,
    /// Lets that part end at the moment that is shown.
    pub(crate) grows: bool,
    /// Shows only the voxels of chosen people.
    pub(crate) only_chosen: bool,
    pub(crate) viewpoint: Viewpoint,
    /// Is how many seconds of the recording pass in a second.
    pub(crate) speed: f32,
    /// Is the size of the last picture.
    pub(crate) picture: PictureSize,
    /// Is the size of all text and controls, as a factor.
    pub(crate) text: f32,
    /// Shows the time that people spent in each place.
    pub(crate) has_voxels: bool,
    /// Shows people as figures.
    pub(crate) has_people: bool,
    /// Shows the names of people who are shown.
    pub(crate) has_names: bool,
    /// Shows animals and shopkeepers.
    pub(crate) has_animals: bool,
    /// Shows the way that everyone took.
    pub(crate) has_trails: bool,
    /// Shows the map of the game, if it is on this computer.
    pub(crate) has_map: bool,
    /// Leaves out what hides the map from outside, such as crowns of trees.
    pub(crate) cuts_trees: bool,
    pub(crate) resolution: Resolution,
    pub(crate) textures: TextureQuality,
    pub(crate) shadows: Shadows,
    pub(crate) weather: WeatherChoice,
    /// Shows mist with shafts of light, which the game only has with volumetric fog.
    pub(crate) has_mist: bool,
    /// Smooths edges, which otherwise look like stairs.
    pub(crate) has_smooth_edges: bool,
    /// Draws a map 30 times in a second while the camera rests, and not with every refresh.
    pub(crate) is_steady: bool,
    /// Draws at most 15 pictures in a second while another window has the focus.
    pub(crate) is_calm: bool,
}

impl Settings {
    /// Returns the time that voxels show at a moment.
    pub(crate) fn range(&self, moment: Duration) -> Range<Moment> {
        let Range { start, end } = self.time;
        match self.grows {
            true => start..end.min(moment.into()).max(start),
            false => start..end,
        }
    }

    /// Stops everything that is about chosen people.
    pub(crate) fn let_go(&mut self) {
        self.viewpoint = Viewpoint::Free;
        self.only_chosen = false;
    }
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            look: Look::default(),
            detail: Detail::default(),
            reach: 4,
            least: 0.5,
            time: Moment::BEGIN..Moment::MAX,
            grows: false,
            only_chosen: false,
            viewpoint: Viewpoint::default(),
            speed: 1.0,
            picture: PictureSize::default(),
            text: 1.0,
            has_voxels: true,
            has_people: true,
            has_names: true,
            has_animals: true,
            has_trails: true,
            has_map: true,
            cuts_trees: true,
            resolution: Resolution::default(),
            textures: TextureQuality::default(),
            shadows: Shadows::default(),
            weather: WeatherChoice::default(),
            has_mist: true,
            has_smooth_edges: true,
            is_steady: false,
            is_calm: false,
        }
    }
}

/// Is how fine voxels are.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) enum Detail {
    Coarse,
    #[default]
    Medium,
    Fine,
}

impl Detail {
    /// Returns the side of a voxel in meters.
    pub(crate) fn voxel(self) -> f32 {
        match self {
            Detail::Coarse => 0.25,
            Detail::Medium => 0.125,
            Detail::Fine => 0.0625,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fewer_pixels_still_cover_the_whole_view() {
        let of = |resolution: Resolution| resolution.of(uvec2(1366, 767));
        assert_eq!(of(Resolution::Full), None);
        assert_eq!(of(Resolution::ThreeQuarters), Some(uvec2(1025, 576)));
        assert_eq!(of(Resolution::Half), Some(uvec2(683, 384)));
        // Not even the smallest window has nothing to draw.
        assert_eq!(Resolution::Half.of(UVec2::ONE), Some(UVec2::ONE));
    }
}
