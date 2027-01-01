//! Remembers the window and how everything looks until the next start.

use std::path::{Path, PathBuf};
use std::{fs, io};

use lycan_render::{Look, Shadows};
use lycan_volume::FARTHEST;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::settings::{Detail, LEAST, Resolution, Settings, TextureQuality, WeatherChoice};

/// Has what the next start needs to look like the last one, in the blocks of its file.
///
/// Whatever is missing there gets its default.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Memory {
    #[serde(serialize_with = "hcl::ser::block")]
    pub(crate) window: Window,
    #[serde(serialize_with = "hcl::ser::block")]
    view: View,
    #[serde(serialize_with = "hcl::ser::block")]
    graphics: Graphics,
}

/// Is what the window itself looks like.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Window {
    /// Is the size of the window, in pixels at the scale of the screen.
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) is_maximized: bool,
    /// Is the size of all text and controls, as a factor.
    pub(crate) text: f32,
    pub(crate) has_single_keys: bool,
    pub(crate) has_list: bool,
}

/// Is what of a recording is shown.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct View {
    has_voxels: bool,
    has_people: bool,
    has_names: bool,
    has_animals: bool,
    has_trails: bool,
    has_map: bool,
    cuts_trees: bool,
    weather: WeatherChoice,
    look: Look,
    detail: Detail,
    reach: usize,
    least: f32,
}

/// Is how well everything is drawn.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Graphics {
    resolution: Resolution,
    textures: TextureQuality,
    shadows: Shadows,
    has_mist: bool,
    has_smooth_edges: bool,
    is_steady: bool,
    is_calm: bool,
}

impl Default for Memory {
    fn default() -> Self {
        Memory::new(Window::default(), &Settings::default())
    }
}

impl Default for Window {
    fn default() -> Self {
        Window {
            width: 1600.0,
            height: 900.0,
            is_maximized: false,
            text: 1.0,
            has_single_keys: true,
            has_list: true,
        }
    }
}

impl Default for View {
    fn default() -> Self {
        View::new(&Settings::default())
    }
}

impl Default for Graphics {
    fn default() -> Self {
        Graphics::new(&Settings::default())
    }
}

impl View {
    fn new(settings: &Settings) -> Self {
        View {
            has_voxels: settings.has_voxels,
            has_people: settings.has_people,
            has_names: settings.has_names,
            has_animals: settings.has_animals,
            has_trails: settings.has_trails,
            has_map: settings.has_map,
            cuts_trees: settings.cuts_trees,
            weather: settings.weather,
            look: settings.look,
            detail: settings.detail,
            reach: settings.reach,
            least: settings.least,
        }
    }
}

impl Graphics {
    fn new(settings: &Settings) -> Self {
        Graphics {
            resolution: settings.resolution,
            textures: settings.textures,
            shadows: settings.shadows,
            has_mist: settings.has_mist,
            has_smooth_edges: settings.has_smooth_edges,
            is_steady: settings.is_steady,
            is_calm: settings.is_calm,
        }
    }
}

impl Memory {
    /// Notes what the window and everything in it look like.
    pub(crate) fn new(window: Window, settings: &Settings) -> Self {
        Memory {
            window,
            view: View::new(settings),
            graphics: Graphics::new(settings),
        }
    }

    /// Changes the settings to what they were.
    pub(crate) fn restore(&self, settings: &mut Settings) {
        settings.has_voxels = self.view.has_voxels;
        settings.has_people = self.view.has_people;
        settings.has_names = self.view.has_names;
        settings.has_animals = self.view.has_animals;
        settings.has_trails = self.view.has_trails;
        settings.has_map = self.view.has_map;
        settings.cuts_trees = self.view.cuts_trees;
        settings.weather = self.view.weather;
        settings.look = self.view.look;
        settings.detail = self.view.detail;
        settings.reach = self.view.reach;
        settings.least = self.view.least;
        settings.text = self.window.text;
        settings.resolution = self.graphics.resolution;
        settings.textures = self.graphics.textures;
        settings.shadows = self.graphics.shadows;
        settings.has_mist = self.graphics.has_mist;
        settings.has_smooth_edges = self.graphics.has_smooth_edges;
        settings.is_steady = self.graphics.is_steady;
        settings.is_calm = self.graphics.is_calm;
    }

    /// Replaces what the program can't show, because anyone can change the file.
    fn repaired(mut self) -> Self {
        let default = Memory::default();
        let or = |value: f32, other: f32| if value.is_finite() { value } else { other };
        let (window, view) = (&mut self.window, &mut self.view);
        window.width = or(window.width, default.window.width).clamp(560.0, 16_384.0);
        window.height = or(window.height, default.window.height).clamp(340.0, 16_384.0);
        window.text = or(window.text, default.window.text).clamp(0.8, 2.0);
        view.reach = view.reach.clamp(1, FARTHEST);
        view.least = or(view.least, default.view.least).clamp(*LEAST.start(), *LEAST.end());
        self
    }
}

/// Is why the settings of the last time can't be read.
#[derive(Debug, Error)]
pub enum Error {
    #[error(transparent)]
    Read(#[from] io::Error),
    #[error("line {line}: {message}")]
    Text { line: usize, message: String },
    /// Names a value that no setting can have, whose line nobody knows.
    #[error("{0}")]
    Value(String),
}

impl From<hcl::Error> for Error {
    fn from(error: hcl::Error) -> Self {
        match error {
            hcl::Error::Parse(e) => Error::Text {
                line: e.location().line(),
                message: e.message().to_owned(),
            },
            e => Error::Value(e.to_string()),
        }
    }
}

/// Reads and writes the file with the memory.
#[derive(Debug)]
pub(crate) struct Store {
    /// Is missing when there is no place for it, or when the user has to correct it first.
    path: Option<PathBuf>,
}

impl Store {
    /// Finds the file in the folder where programs of the user keep their settings.
    pub(crate) fn open() -> Self {
        let folder = dirs::config_dir();
        Store {
            path: folder.map(|folder| folder.join("lycan").join("config.hcl")),
        }
    }

    /// Returns what was saved, or what a first start needs.
    ///
    /// # Errors
    ///
    /// Fails when the file has a mistake, and then nothing replaces it later.
    pub(crate) fn read(&mut self) -> Result<Memory, Error> {
        let Some(path) = &self.path else {
            return Ok(Memory::default());
        };
        let memory = read(path);
        if memory.is_err() {
            self.path = None;
        }
        memory
    }

    /// Saves the memory for the next start.
    ///
    /// # Errors
    ///
    /// Fails when the file can't be written.
    pub(crate) fn write(&self, memory: &Memory) -> Result<(), Error> {
        match &self.path {
            Some(path) => write(path, memory),
            None => Ok(()),
        }
    }
}

fn read(path: &Path) -> Result<Memory, Error> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(hcl::from_str::<Memory>(&text)?.repaired()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Memory::default()),
        Err(e) => Err(e.into()),
    }
}

fn write(path: &Path, memory: &Memory) -> Result<(), Error> {
    let text = hcl::to_string(memory)?;
    // The file itself may be somewhere else, with only a link to it here.
    let path = path.canonicalize().unwrap_or_else(|_| path.to_owned());
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    // Half a file never takes the place of a whole one.
    let part = path.with_extension("hcl.part");
    fs::write(&part, text)?;
    Ok(fs::rename(part, path)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Returns a store in a folder of its own, which has this text already.
    fn store(name: &str, text: Option<&str>) -> (Store, PathBuf) {
        let folder = std::env::temp_dir().join(format!("lycan-{name}-{}", std::process::id()));
        let path = folder.join("config.hcl");
        if let Some(text) = text {
            fs::create_dir_all(&folder).unwrap();
            fs::write(&path, text).unwrap();
        }
        (Store { path: Some(path) }, folder)
    }

    #[test]
    fn settings_come_back_as_they_were() {
        let settings = Settings {
            text: 1.4,
            look: Look::Fog,
            detail: Detail::Fine,
            reach: 2,
            least: 7.3,
            has_voxels: false,
            has_people: false,
            has_names: false,
            has_animals: false,
            has_trails: false,
            has_map: false,
            cuts_trees: false,
            resolution: Resolution::ThreeQuarters,
            textures: TextureQuality::High,
            shadows: Shadows::Whole,
            weather: WeatherChoice::Fog,
            has_mist: false,
            has_smooth_edges: false,
            is_steady: true,
            is_calm: true,
            ..Settings::default()
        };
        let window = Window {
            width: 800.5,
            height: 600.0,
            is_maximized: true,
            text: 1.4,
            has_single_keys: false,
            has_list: false,
        };
        let (mut store, folder) = store("settings", None);
        assert_eq!(store.read().unwrap(), Memory::default());
        store
            .write(&Memory::new(window.clone(), &settings))
            .unwrap();
        let memory = store.read().unwrap();
        fs::remove_dir_all(folder).unwrap();
        assert_eq!(memory.window, window);
        let mut restored = Settings::default();
        memory.restore(&mut restored);
        assert_eq!(restored, settings);
    }

    #[test]
    fn missing_settings_are_defaults() {
        let text = "# Only this matters to me.\nview {\n  look = \"Fog\"\n}\nold = 3\n";
        let (mut store, folder) = store("missing", Some(text));
        let memory = store.read().unwrap();
        fs::remove_dir_all(folder).unwrap();
        let mut expected = Memory::default();
        expected.view.look = Look::Fog;
        assert_eq!(memory, expected);
    }

    #[test]
    fn a_file_with_a_mistake_stays_as_it_is() {
        for (text, why) in [
            ("view {\n  look = \n}\n", "line 2: "),
            ("view {\n  look = \"Foog\"\n}\n", "unknown variant `Foog`"),
        ] {
            let (mut store, folder) = store("mistake", Some(text));
            let error = store.read().unwrap_err().to_string();
            store.write(&Memory::default()).unwrap();
            let left = fs::read_to_string(folder.join("config.hcl")).unwrap();
            fs::remove_dir_all(folder).unwrap();
            assert!(error.starts_with(why), "{error}");
            assert_eq!(left, text);
        }
    }

    #[test]
    fn a_broken_file_still_gives_a_window_that_can_be_used() {
        let mut broken = Memory::default();
        broken.window.width = f32::NAN;
        broken.window.height = -5.0;
        broken.window.text = 90.0;
        broken.view.reach = 0;
        broken.view.least = f32::INFINITY;
        let mut expected = Memory::default();
        expected.window.height = 340.0;
        expected.window.text = 2.0;
        expected.view.reach = 1;
        assert_eq!(broken.repaired(), expected);
        assert_eq!(Memory::default().repaired(), Memory::default());
    }
}
