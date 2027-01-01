//! Finds the files of a map in the workshop folders of Steam.

use std::env;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::error::Error;
use crate::resource::Resource;

/// Is the number of the game at Steam, which names the folder with its workshop items.
const GAME: &str = "590830";
/// Are the folders of the game itself, from which maps can use materials.
const SHARED: [&str; 2] = ["core", "addons/base/Assets"];

/// Has the folders in which the files of a map can be.
#[derive(Clone, Debug)]
pub(crate) struct Folders {
    folders: Vec<PathBuf>,
}

impl Folders {
    /// Returns the folders for the map with this name, if it is on this computer.
    pub(crate) fn find(map: &str) -> Option<Self> {
        let steam = env::home_dir()?.join(".local/share/Steam");
        Folders::find_in(&libraries(&steam), map)
    }

    fn find_in(libraries: &[PathBuf], map: &str) -> Option<Self> {
        let item = item(libraries, map)?;
        let shared = libraries
            .iter()
            .flat_map(|library| SHARED.map(|folder| installed(library).join(folder)));
        let folders = [item].into_iter().chain(shared).collect();
        Some(Folders { folders })
    }

    /// Returns where the compiled form of a file is.
    pub(crate) fn path(&self, name: &str) -> Option<PathBuf> {
        let name = compiled(name);
        let paths = self.folders.iter().map(|folder| folder.join(&name));
        paths.into_iter().find(|path| path.is_file())
    }

    /// Returns the names of all files with an ending in a folder and those below it, in their order.
    pub(crate) fn all(&self, folder: &str, ending: &str) -> Vec<String> {
        let ending = compiled(&format!(".{ending}"));
        let mut found = Vec::new();
        for root in &self.folders {
            let mut open = vec![root.join(folder)];
            while let Some(folder) = open.pop() {
                for item in fs::read_dir(folder).into_iter().flatten().flatten() {
                    // A link could lead around in a circle.
                    if item.file_type().is_ok_and(|kind| kind.is_dir()) {
                        open.push(item.path());
                    }
                    let path = item.path();
                    let name = path.strip_prefix(root).ok().and_then(Path::to_str);
                    let name = name.and_then(|name| name.strip_suffix(&ending));
                    found.extend(
                        name.map(|name| format!("{name}.{}", &ending[1..ending.len() - 2])),
                    );
                }
            }
        }
        found.sort();
        found.dedup();
        found
    }

    /// Opens a file by its name, whose kind is in the error when it is missing.
    pub(crate) fn open(&self, name: &str, kind: &'static str) -> Result<Resource, Error> {
        Resource::open(&self.path(name).ok_or(Error::Missing(kind))?)
    }

    /// Reads a picture, which the game does not compile.
    pub(crate) fn picture(&self, name: &str) -> Result<Vec<u8>, Error> {
        let mut paths = self.folders.iter().map(|folder| folder.join(name));
        let path = paths.find(|path| path.is_file());
        Ok(fs::read(path.ok_or(Error::Missing("picture"))?)?)
    }

    /// Returns folders that only consist of this one.
    #[cfg(test)]
    pub(crate) fn only(folder: PathBuf) -> Self {
        Folders {
            folders: vec![folder],
        }
    }
}

/// Returns the folder with the game itself, if it is on this computer.
pub fn game() -> Option<PathBuf> {
    let steam = env::home_dir()?.join(".local/share/Steam");
    let folders = libraries(&steam).into_iter();
    folders
        .map(|library| installed(&library))
        .find(|folder| folder.is_dir())
}

/// Returns which version of its files a map has, if Steam knows that.
///
/// It is another one after each update.
pub fn version(map: &str) -> Option<String> {
    let steam = env::home_dir()?.join(".local/share/Steam");
    version_in(&libraries(&steam), map)
}

fn version_in(libraries: &[PathBuf], map: &str) -> Option<String> {
    let item = item(libraries, map)?;
    let workshop = item.ancestors().nth(3)?;
    let list = fs::read_to_string(workshop.join(format!("appworkshop_{GAME}.acf"))).ok()?;
    let mut lines = list.lines().map(|line| {
        let mut parts = quoted(line);
        (parts.next(), parts.next())
    });
    // The versions that are here come before those that Steam could get.
    lines.find(|line| *line == (item.file_name().and_then(OsStr::to_str), None))?;
    let (_, version) = lines.find(|(name, _)| *name == Some("manifest"))?;
    version.map(str::to_owned)
}

/// Returns the folder of the workshop item with a map.
fn item(libraries: &[PathBuf], map: &str) -> Option<PathBuf> {
    // The name comes from a recording, and must not lead out of the folders.
    if map.is_empty() || map.contains(['/', '\\']) {
        return None;
    }
    let scene = compiled(&format!("scenes/{map}.scene"));
    let items = libraries.iter().flat_map(|library| {
        let items = library.join("steamapps/workshop/content").join(GAME);
        fs::read_dir(items).into_iter().flatten().flatten()
    });
    let items = items.map(|item| item.path());
    let changed = |item: &PathBuf| {
        let data = fs::metadata(item.join(&scene));
        data.and_then(|data| data.modified())
            .unwrap_or(SystemTime::UNIX_EPOCH)
    };
    // Several items can have a map with this name, of which the newest is played most likely.
    items
        .filter(|item| item.join(&scene).is_file())
        .max_by_key(changed)
}

/// Returns where the game is when a library of Steam has it.
fn installed(library: &Path) -> PathBuf {
    library.join("steamapps/common/sbox")
}

/// Returns the name of the compiled form of a file.
fn compiled(name: &str) -> String {
    let mut name = name.to_lowercase().replace('\\', "/");
    name.push_str("_c");
    name
}

/// Returns the texts in quotes on a line of a list of Steam, which are a name and mostly its value.
fn quoted(line: &str) -> impl Iterator<Item = &str> {
    line.split('"').skip(1).step_by(2)
}

/// Returns all folders in which Steam installs games.
fn libraries(steam: &Path) -> Vec<PathBuf> {
    let list = fs::read_to_string(steam.join("steamapps/libraryfolders.vdf")).unwrap_or_default();
    let others = list.lines().filter_map(|line| {
        let mut parts = quoted(line);
        (parts.next()? == "path").then(|| parts.next())?
    });
    let others = others.map(PathBuf::from);
    let mut libraries: Vec<PathBuf> = [steam.to_owned()].into_iter().chain(others).collect();
    libraries.dedup();
    libraries
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Creates an empty folder for a test.
    fn folder(name: &str) -> PathBuf {
        let folder = env::temp_dir().join(format!("lycan_map-{name}-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn finds_the_item_with_the_scene() {
        let steam = folder("find");
        let item = steam.join("steamapps/workshop/content/590830/2");
        fs::create_dir_all(item.join("scenes")).unwrap();
        fs::create_dir_all(steam.join("steamapps/workshop/content/590830/1/scenes")).unwrap();
        fs::write(item.join("scenes/pond.scene_c"), "").unwrap();
        fs::write(
            steam.join("steamapps/libraryfolders.vdf"),
            "\"0\"\n{\n\t\"path\"\t\t\"/games\"\n}",
        )
        .unwrap();

        let libraries = libraries(&steam);
        assert_eq!(libraries, [steam.clone(), PathBuf::from("/games")]);
        let folders = Folders::find_in(&libraries, "Pond").unwrap();
        assert_eq!(
            folders.path("Scenes/Pond.scene").unwrap(),
            item.join("scenes/pond.scene_c")
        );
        assert!(folders.path("scenes/other.scene").is_none());
        assert!(Folders::find_in(&libraries, "city").is_none());
        assert!(Folders::find_in(&libraries, "../scenes/pond").is_none());
        fs::remove_dir_all(steam).unwrap();
    }
    #[test]
    fn an_update_changes_the_version() {
        let steam = folder("version");
        let workshop = steam.join("steamapps/workshop");
        let scenes = workshop.join("content/590830/2/scenes");
        fs::create_dir_all(&scenes).unwrap();
        fs::write(scenes.join("pond.scene_c"), "").unwrap();
        let libraries = libraries(&steam);
        assert_eq!(version_in(&libraries, "pond"), None, "Steam has no list");
        for version in ["70", "71"] {
            let item = |number: &str, version: &str| {
                format!(
                    "\t\t\"{number}\"\n\t\t{{\n\t\t\t\"size\"\t\t\"2\"\n\t\t\t\"manifest\"\t\t\"{version}\"\n\t\t}}\n"
                )
            };
            let here = item("1", "5") + &item("2", version) + &item("3", "6");
            let list = here + &item("2", "99");
            fs::write(workshop.join("appworkshop_590830.acf"), list).unwrap();
            assert_eq!(version_in(&libraries, "pond").as_deref(), Some(version));
        }
        assert_eq!(version_in(&libraries, "city"), None);
        fs::remove_dir_all(steam).unwrap();
    }
}
