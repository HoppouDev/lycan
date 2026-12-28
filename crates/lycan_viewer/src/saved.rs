//! Remembers the window and how everything looks until the next start.

use bevy::prelude::*;
use bevy::settings::{ReflectSettingsGroup, SaveSettingsSync, SettingsGroup, SettingsPlugin};

use crate::render::Look;
use crate::settings::Detail;
use crate::settings::{LEAST, Settings};
use lycan_volume::FARTHEST;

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
    pub(crate) look: Look,
    pub(crate) detail: Detail,
    pub(crate) reach: usize,
    pub(crate) least: f32,
    pub(crate) has_voxels: bool,
    pub(crate) has_people: bool,
    pub(crate) has_names: bool,
    pub(crate) has_trails: bool,
    pub(crate) has_map: bool,
    pub(crate) cuts_trees: bool,
    pub(crate) is_calm: bool,
}

impl Default for Memory {
    fn default() -> Self {
        let settings = Settings::default();
        Memory {
            width: 1600.0,
            height: 900.0,
            is_maximized: false,
            text: settings.text,
            has_single_keys: true,
            look: settings.look,
            detail: settings.detail,
            reach: settings.reach,
            least: settings.least,
            has_voxels: settings.has_voxels,
            has_people: settings.has_people,
            has_names: settings.has_names,
            has_trails: settings.has_trails,
            has_map: settings.has_map,
            cuts_trees: settings.cuts_trees,
            is_calm: settings.is_calm,
        }
    }
}

impl Memory {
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
