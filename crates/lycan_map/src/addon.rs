//! Keeps a copy of Puddle Pond: Mouse Fishing, so that no update can change what this program shows.
//!
//! sbox.game only has the code of the addon, and everything else comes from the workshop of Steam.
//! So the copy is made from Steam's folder once it has exactly the version that this program was made for.

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError};

use thiserror::Error;

use crate::character::{Species, Wardrobe};
use crate::folders::{Folders, GAME, item, libraries, shared, steam, version_of};
use crate::map::Map;

/// Is the number of the addon in the workshop.
const ITEM: &str = "3828581699";
/// Is the version to keep, together with the sizes below.
pub(crate) const VERSION: &str = "7063128839062893668";
/// Is how much this version has, which is what Steam says about it.
const SIZE: Size = Size {
    files: 1707,
    bytes: 534_550_964,
};
/// Are the endings of sounds, shaders, code and styles, which take half of the room and are never read.
const UNUSED: [&str; 8] = [
    "vsnd_c", "sound_c", "msc_c", "shader_c", "shader", "hlsl", "cll", "scss",
];
/// Are the folders in which Steam may keep what its console downloads, which depends on its version.
const DOWNLOADS: [&str; 4] = ["", "ubuntu12_32", "linux64", "steamrt64"];
/// Is the folder with what belongs to the addon.
const OWN: &str = "addon";
/// Is the folder with what it needs from the game itself.
const SHARED: &str = "engine";
/// Is the size of textures while the copy is checked, which reads the same files as any other.
const MOST: u32 = 512;

/// Says why there is no copy of the addon.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum FetchError {
    /// Means that Steam has another version by now.
    #[error("Steam has version {0} of the addon")]
    Other(String),
    /// Means that Steam does not have all of it.
    #[error("the addon has {files} files with {bytes} bytes, which is not all of it")]
    Incomplete {
        /// Is how many files there are.
        files: usize,
        /// Is how many bytes they have.
        bytes: u64,
    },
    /// Names something that can only be read from Steam's folder, and not from the copy.
    #[error("the copy of the addon differs: {0}")]
    Different(String),
    /// Means that a file can't be copied.
    #[error(transparent)]
    Copy(#[from] io::Error),
}

/// Is how much a folder has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Size {
    files: usize,
    bytes: u64,
}

/// Returns what has to be entered in Steam's console to get the version that is kept.
pub fn console_command() -> String {
    format!("download_depot {GAME} {GAME} {VERSION}")
}

/// Copies the addon into the data folder of the user, if it has this map and is not there yet.
///
/// Calls `begin` before that, because it takes a few seconds.
/// Until the copy is there, everything is read from Steam's folder.
///
/// # Errors
///
/// Fails when Steam has another version, or when the copy can't be made.
pub fn fetch(map: &str, begin: impl FnOnce()) -> Result<(), FetchError> {
    match root().zip(steam()) {
        Some((root, steam)) => fetch_to(&root, &steam, map, SIZE, begin),
        None => Ok(()),
    }
}

/// Returns the folders of the copy, if it is there and has this map.
pub(crate) fn kept(map: &str) -> Option<Folders> {
    kept_in(&root()?.join(VERSION), map)
}

/// Returns the folder for all versions of the addon.
fn root() -> Option<PathBuf> {
    Some(dirs::data_dir()?.join("lycan").join("addon"))
}

fn kept_in(copy: &Path, map: &str) -> Option<Folders> {
    let folders = Folders::new([OWN, SHARED].map(|folder| copy.join(folder)).into());
    folders.has(map).then_some(folders)
}

fn fetch_to(
    root: &Path,
    steam: &Path,
    map: &str,
    size: Size,
    begin: impl FnOnce(),
) -> Result<(), FetchError> {
    let copy = root.join(VERSION);
    if kept_in(&copy, map).is_some() {
        return Ok(());
    }
    let libraries = libraries(steam);
    let item = item(&libraries, map).filter(|item| item.ends_with(ITEM));
    let version = item.as_deref().and_then(version_of);
    let pinned = item.filter(|_| version.as_deref() == Some(VERSION));
    let downloads = DOWNLOADS.map(|folder| {
        let downloads = steam.join(folder).join("steamapps/content");
        downloads.join(format!("app_{GAME}/depot_{GAME}"))
    });
    let has_map = |folder: &PathBuf| Folders::new(vec![folder.clone()]).has(map);
    let Some(source) = pinned.into_iter().chain(downloads).find(has_map) else {
        return version.map_or(Ok(()), |found| Err(FetchError::Other(found)));
    };
    check(&source, size)?;

    fs::create_dir_all(root)?;
    // Another window may make the same copy, and this waits for it.
    let lock = File::create(root.join("lock"))?;
    lock.lock()?;
    if kept_in(&copy, map).is_some() {
        return Ok(());
    }
    begin();
    let part = root.join(format!("{VERSION}.part"));
    // Whatever is there belongs to a program that was stopped.
    remove(&part)?;
    let made = make(&source, &part, &shared(&libraries))
        // Steam may have updated it meanwhile.
        .and_then(|()| check(&source, size));
    if let Err(e) = made {
        remove(&part)?;
        return Err(e);
    }
    fs::rename(&part, &copy)?;
    for other in fs::read_dir(root)?.flatten().map(|other| other.path()) {
        if other.is_dir() && other != copy {
            remove(&other)?;
        }
    }
    Ok(())
}

/// Makes a copy, and checks that it is as good as the folders that it comes from.
fn make(source: &Path, part: &Path, shared: &[PathBuf]) -> Result<(), FetchError> {
    let own = part.join(OWN);
    for (path, _) in files(source)? {
        let is_unused = |ending: &OsStr| UNUSED.iter().any(|unused| ending == *unused);
        if !path.extension().is_some_and(is_unused) {
            copy(&path, source, &own)?;
        }
    }
    // The game has far more than the addon needs, so this finds out what that is.
    let seen = Arc::default();
    let folders = [own].into_iter().chain(shared.iter().cloned()).collect();
    let whole = problems(&Folders::seen_by(folders, &seen));
    for path in &*seen.lock().unwrap_or_else(PoisonError::into_inner) {
        if let Some(root) = shared.iter().find(|root| path.starts_with(root)) {
            copy(path, root, &part.join(SHARED))?;
        }
    }
    let copied = problems(&Folders::new([OWN, SHARED].map(|it| part.join(it)).into()));
    let difference = copied.symmetric_difference(&whole).next();
    difference.map_or(Ok(()), |it| Err(FetchError::Different(it.clone())))
}

/// Reads every map of the addon with everyone on it, and returns what is missing there.
fn problems(folders: &Folders) -> BTreeSet<String> {
    let mut problems = BTreeSet::new();
    for scene in folders.all("scenes", "scene") {
        let name = Path::new(&scene).file_stem().and_then(OsStr::to_str);
        // Parts of scenes are in folders below.
        let Some(map) = name.filter(|name| scene == format!("scenes/{name}.scene")) else {
            continue;
        };
        let found = Map::read(folders, map, MOST).map(|map| map.problems);
        let found = found.unwrap_or_else(|e| vec![e.to_string()]);
        problems.extend(found.into_iter().map(|problem| format!("{map}: {problem}")));
        for species in [Species::Mouse].into_iter().chain(Species::ANIMALS) {
            let found = Wardrobe::read_species(folders, map, MOST, species);
            let found = found.map(|wardrobe| wardrobe.problems);
            let found = found.unwrap_or_else(|e| vec![e.to_string()]);
            let note = |problem| format!("{map}, {species:?}: {problem}");
            problems.extend(found.into_iter().map(note));
        }
    }
    problems
}

/// Checks that a folder has everything that Steam says about it.
fn check(folder: &Path, size: Size) -> Result<(), FetchError> {
    let all = files(folder)?;
    let (files, bytes) = (all.len(), all.iter().map(|(_, bytes)| bytes).sum());
    match (Size { files, bytes }) == size {
        true => Ok(()),
        false => Err(FetchError::Incomplete { files, bytes }),
    }
}

/// Returns all files in a folder and those below it, with their sizes.
fn files(folder: &Path) -> io::Result<Vec<(PathBuf, u64)>> {
    let mut found = Vec::new();
    let mut open = vec![folder.to_owned()];
    while let Some(folder) = open.pop() {
        for entry in fs::read_dir(folder)? {
            let entry = entry?;
            // This does not follow links, which could lead anywhere.
            let data = entry.metadata()?;
            if data.is_dir() {
                open.push(entry.path());
            } else if data.is_file() {
                found.push((entry.path(), data.len()));
            }
        }
    }
    Ok(found)
}

/// Copies a file to the same place in another folder.
fn copy(path: &Path, from: &Path, to: &Path) -> io::Result<()> {
    let to = to.join(path.strip_prefix(from).map_err(io::Error::other)?);
    if let Some(folder) = to.parent() {
        fs::create_dir_all(folder)?;
    }
    fs::copy(path, to).map(|_| ())
}

/// Removes a folder of this program, if it is there.
fn remove(folder: &Path) -> io::Result<()> {
    match fs::remove_dir_all(folder) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::env;

    use super::*;

    /// Is a made up computer with the addon, which goes away with this.
    struct Computer(PathBuf);

    impl Computer {
        /// Creates one whose Steam has this version, with a file for each of these names.
        fn new(name: &str, version: &str, names: &[&str]) -> Self {
            let root = env::temp_dir().join(format!("lycan_map-{name}-{}", std::process::id()));
            let computer = Computer(root);
            for name in names {
                computer.write(&format!("workshop/content/{GAME}/{ITEM}/{name}"));
            }
            let list = format!("\"{ITEM}\"\n{{\n\"manifest\" \"{version}\"\n}}");
            let workshop = computer.steam().join("steamapps/workshop");
            fs::write(workshop.join(format!("appworkshop_{GAME}.acf")), list).unwrap();
            computer
        }

        fn steam(&self) -> PathBuf {
            self.0.join("steam")
        }

        fn copy(&self) -> PathBuf {
            self.0.join("addons").join(VERSION)
        }

        /// Writes a file of 4 bytes.
        fn write(&self, name: &str) {
            let path = self.steam().join("steamapps").join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "1234").unwrap();
        }

        /// Gets the addon, which should have this many files, and returns whether a copy was made.
        fn fetch(&self, map: &str, count: usize) -> Result<bool, FetchError> {
            let size = Size {
                files: count,
                bytes: 4 * count as u64,
            };
            let has_begun = Cell::new(false);
            let begin = || has_begun.set(true);
            let root = self.0.join("addons");
            fetch_to(&root, &self.steam(), map, size, begin).map(|()| has_begun.get())
        }
    }

    impl Drop for Computer {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_copy_has_no_sounds_and_shaders() {
        let names = ["scenes/pond.scene_c", "a/fur.png", "a/b.vsnd_c", "c.shader"];
        let computer = Computer::new("kinds", VERSION, &names);
        assert!(computer.fetch("pond", 4).unwrap());
        let found = files(&computer.copy().join(OWN)).unwrap();
        let mut found: Vec<PathBuf> = found.into_iter().map(|(path, _)| path).collect();
        found.sort();
        let own = ["a/fur.png", "scenes/pond.scene_c"];
        assert_eq!(found, own.map(|name| computer.copy().join(OWN).join(name)));
        assert!(!computer.fetch("pond", 4).unwrap(), "it was there already");
    }

    #[test]
    fn a_map_comes_from_the_addon_and_others_from_steam() {
        let computer = Computer::new("maps", VERSION, &["scenes/pond.scene_c"]);
        computer.write(&format!("workshop/content/{GAME}/7/scenes/city.scene_c"));
        assert!(!computer.fetch("city", 1).unwrap(), "others need no copy");
        assert!(!computer.fetch("nowhere", 1).unwrap());
        assert!(computer.fetch("pond", 1).unwrap());
        let kept = kept_in(&computer.copy(), "Pond").unwrap();
        let scene = kept.path("scenes/pond.scene").unwrap();
        assert!(scene.starts_with(computer.copy()));
        assert!(kept_in(&computer.copy(), "city").is_none());
        assert!(kept_in(&computer.copy(), "../scenes/pond").is_none());
    }

    #[test]
    fn an_incomplete_addon_is_not_taken() {
        let computer = Computer::new("half", VERSION, &["scenes/pond.scene_c"]);
        let error = computer.fetch("pond", 2).unwrap_err();
        assert!(matches!(
            error,
            FetchError::Incomplete { files: 1, bytes: 4 }
        ));
        assert!(!computer.0.join("addons").exists());
    }

    #[test]
    fn half_a_copy_starts_over_and_older_ones_go() {
        let computer = Computer::new("over", VERSION, &["scenes/pond.scene_c"]);
        let root = computer.0.join("addons");
        let part = format!("{VERSION}.part");
        for name in [&part[..], "70"] {
            fs::create_dir_all(root.join(name).join("addon/scenes")).unwrap();
        }
        fs::write(root.join(&part).join("addon/left"), "").unwrap();
        assert!(computer.fetch("pond", 1).unwrap());
        assert!(!computer.copy().join("addon/left").exists());
        assert!(!root.join(part).exists() && !root.join("70").exists());
    }

    #[test]
    fn another_version_is_only_taken_from_the_console() {
        let computer = Computer::new("other", "71", &["scenes/pond.scene_c"]);
        let error = computer.fetch("pond", 1).unwrap_err();
        assert_eq!(error.to_string(), "Steam has version 71 of the addon");
        let downloaded = format!("content/app_{GAME}/depot_{GAME}/scenes/pond.scene_c");
        computer.write(&downloaded);
        assert!(computer.fetch("pond", 1).unwrap());
        assert_eq!(
            console_command(),
            format!("download_depot {GAME} {GAME} {VERSION}")
        );
    }

    #[test]
    #[ignore = "needs the files of the game"]
    fn the_copy_shows_the_same_as_steams_folder() {
        let root = env::temp_dir().join(format!("lycan_map-same-{}", std::process::id()));
        fetch_to(&root, &steam().unwrap(), "puddle_pond", SIZE, || ()).unwrap();
        let copy = kept_in(&root.join(VERSION), "puddle_pond").unwrap();
        let whole = Folders::find_in(&libraries(&steam().unwrap()), "puddle_pond").unwrap();
        let [copied, whole] = [copy, whole].map(|folders| {
            let map = Map::read(&folders, "puddle_pond", MOST).unwrap();
            let all = [Species::Mouse].into_iter().chain(Species::ANIMALS);
            let all = all.map(|species| {
                let all = Wardrobe::read_species(&folders, "puddle_pond", MOST, species).unwrap();
                (all.pieces, all.things, all.textures, all.problems)
            });
            (map, all.collect::<Vec<_>>())
        });
        fs::remove_dir_all(root).unwrap();
        assert!(copied.0 == whole.0, "the map differs");
        assert!(copied.1 == whole.1, "somebody differs");
    }
}
