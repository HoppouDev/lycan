//! Remembers the window and how everything looks until the next start.

use bevy::prelude::*;
use bevy::settings::{ReflectSettingsGroup, SaveSettingsSync, SettingsGroup, SettingsPlugin};
use lycan_render::{Look, Shadows};
use lycan_volume::FARTHEST;

use crate::settings::{Detail, LEAST, Settings, TextureQuality, WeatherChoice};

/// Is the name of the folder for it, beside those of other programs.
const NAME: &str = "lycan";

/// Has what the next start needs to look like the last one.
#[derive(Clone, Debug, PartialEq, Reflect, Resource, SettingsGroup)]
#[reflect(Default, SettingsGroup)]
#[settings_group(group = "viewer")]
pub(crate) struct Memory {
    /// Is the size of the window, in pixels at the scale of the screen.
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) is_maximized: bool,
    pub(crate) text: f32,
    pub(crate) has_single_keys: bool,
    pub(crate) has_list: bool,
    pub(crate) look: Look,
    pub(crate) detail: Detail,
    pub(crate) reach: usize,
    pub(crate) least: f32,
    pub(crate) has_voxels: bool,
    pub(crate) has_people: bool,
    pub(crate) has_names: bool,
    pub(crate) has_animals: bool,
    pub(crate) has_trails: bool,
    pub(crate) has_map: bool,
    pub(crate) cuts_trees: bool,
    pub(crate) textures: TextureQuality,
    pub(crate) shadows: Shadows,
    pub(crate) weather: WeatherChoice,
    pub(crate) has_mist: bool,
    pub(crate) has_smooth_edges: bool,
    pub(crate) is_steady: bool,
    pub(crate) is_calm: bool,
}

/// Is what the next start needs besides the settings.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Frame {
    /// Is the size of the window, in pixels at the scale of the screen.
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) is_maximized: bool,
    pub(crate) has_single_keys: bool,
    pub(crate) has_list: bool,
}

impl Default for Memory {
    fn default() -> Self {
        let frame = Frame {
            width: 1600.0,
            height: 900.0,
            is_maximized: false,
            has_single_keys: true,
            has_list: true,
        };
        Memory::new(frame, &Settings::default())
    }
}

impl Memory {
    /// Notes what the window and everything in it look like.
    pub(crate) fn new(frame: Frame, settings: &Settings) -> Self {
        Memory {
            width: frame.width,
            height: frame.height,
            is_maximized: frame.is_maximized,
            has_single_keys: frame.has_single_keys,
            has_list: frame.has_list,
            text: settings.text,
            look: settings.look,
            detail: settings.detail,
            reach: settings.reach,
            least: settings.least,
            has_voxels: settings.has_voxels,
            has_people: settings.has_people,
            has_names: settings.has_names,
            has_animals: settings.has_animals,
            has_trails: settings.has_trails,
            has_map: settings.has_map,
            cuts_trees: settings.cuts_trees,
            textures: settings.textures,
            shadows: settings.shadows,
            weather: settings.weather,
            has_mist: settings.has_mist,
            has_smooth_edges: settings.has_smooth_edges,
            is_steady: settings.is_steady,
            is_calm: settings.is_calm,
        }
    }

    /// Changes the settings to what they were.
    pub(crate) fn restore(&self, settings: &mut Settings) {
        settings.text = self.text;
        settings.look = self.look;
        settings.detail = self.detail;
        settings.reach = self.reach;
        settings.least = self.least;
        settings.has_voxels = self.has_voxels;
        settings.has_people = self.has_people;
        settings.has_names = self.has_names;
        settings.has_animals = self.has_animals;
        settings.has_trails = self.has_trails;
        settings.has_map = self.has_map;
        settings.cuts_trees = self.cuts_trees;
        settings.textures = self.textures;
        settings.shadows = self.shadows;
        settings.weather = self.weather;
        settings.has_mist = self.has_mist;
        settings.has_smooth_edges = self.has_smooth_edges;
        settings.is_steady = self.is_steady;
        settings.is_calm = self.is_calm;
    }

    /// Replaces what the program can't show, because anyone can change the file.
    fn repaired(self) -> Self {
        let default = Memory::default();
        let or = |value: f32, other: f32| if value.is_finite() { value } else { other };
        Memory {
            width: or(self.width, default.width).clamp(560.0, 16_384.0),
            height: or(self.height, default.height).clamp(340.0, 16_384.0),
            text: or(self.text, default.text).clamp(0.8, 2.0),
            reach: self.reach.clamp(1, FARTHEST),
            least: or(self.least, default.least).clamp(*LEAST.start(), *LEAST.end()),
            ..self
        }
    }
}

/// Reads and writes the memory, which has its own small app because the viewer never needs it.
pub(crate) struct Store(App);

impl Store {
    pub(crate) fn open() -> Self {
        let mut app = App::new();
        app.register_type::<Memory>()
            .add_plugins(SettingsPlugin::new(NAME));
        Store(app)
    }

    /// Returns what was saved, or what a first start needs.
    pub(crate) fn read(&self) -> Memory {
        let memory = self.0.world().get_resource::<Memory>();
        memory.cloned().unwrap_or_default().repaired()
    }

    pub(crate) fn write(&mut self, memory: Memory) {
        let world = self.0.world_mut();
        world.insert_resource(memory);
        SaveSettingsSync::Always.apply(world);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_come_back_as_they_were() {
        let settings = Settings {
            text: 1.4,
            look: Look::Fog,
            detail: Detail::Fine,
            reach: 2,
            least: 7.0,
            has_voxels: false,
            has_people: false,
            has_names: false,
            has_animals: false,
            has_trails: false,
            has_map: false,
            cuts_trees: false,
            textures: TextureQuality::High,
            shadows: Shadows::Whole,
            weather: WeatherChoice::Fog,
            has_mist: false,
            has_smooth_edges: false,
            is_steady: true,
            is_calm: true,
            ..Settings::default()
        };
        let frame = Frame {
            width: 800.0,
            height: 600.0,
            is_maximized: true,
            has_single_keys: false,
            has_list: false,
        };
        let mut restored = Settings::default();
        Memory::new(frame, &settings).restore(&mut restored);
        assert_eq!(restored, settings);
    }

    #[test]
    fn a_broken_file_still_gives_a_window_that_can_be_used() {
        let broken = Memory {
            width: f32::NAN,
            height: -5.0,
            text: 90.0,
            reach: 0,
            least: f32::INFINITY,
            ..Memory::default()
        };
        let expected = Memory {
            height: 340.0,
            text: 2.0,
            reach: 1,
            ..Memory::default()
        };
        assert_eq!(broken.repaired(), expected);
        assert_eq!(Memory::default().repaired(), Memory::default());
    }
}
