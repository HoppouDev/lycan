//! Finds recordings that can be opened, and throws them away.

use std::io;
use std::path::{Path, PathBuf};

use lycan_recording::format::{MAPS, RECORDINGS};
use lycan_recording::{UnixTime, folder};
use thiserror::Error;

use super::opened::MapChoice;

/// Tells why a recording can't be thrown away.
#[derive(Debug, Error)]
pub(crate) enum ThrowError {
    #[error(transparent)]
    Look(#[from] io::Error),
    #[error("it is still running, so stop it first")]
    Running,
    #[error("{}: {source}", path.display())]
    File { path: PathBuf, source: io::Error },
    #[error(transparent)]
    Trash(trash::Error),
}

/// Is a map of a recording that can be opened.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Offer {
    pub(crate) folder: PathBuf,
    pub(crate) map: MapChoice,
    /// Is set when the recording has other maps as well.
    pub(crate) is_part: bool,
    pub(crate) map_name: String,
    /// Are when the first and the last capture were taken.
    pub(crate) times: [UnixTime; 2],
}

/// Returns every recording with something in it, the newest first.
pub(crate) fn offers() -> Vec<Offer> {
    let maps = |folder: PathBuf| {
        // A recording without any capture has nothing to show.
        let times = folder::times(&folder).ok()?;
        let names = std::fs::read_to_string(folder.join(MAPS)).unwrap_or_default();
        let has_several = names.lines().count() > 1;
        let offer = move |(map, name): (u32, &str)| Offer {
            folder: folder.clone(),
            map: MapChoice::One(map.into()),
            is_part: has_several,
            map_name: name.to_owned(),
            times,
        };
        Some((0..).zip(names.lines()).map(offer).collect::<Vec<_>>())
    };
    let folders = folder::all(Path::new(RECORDINGS)).into_iter();
    folders.filter_map(maps).flatten().collect()
}

/// Moves a whole recording to the trash of the desktop, from which it can come back.
pub(crate) fn throw_away(folder: &Path) -> Result<(), ThrowError> {
    if folder::is_running(folder)? {
        return Err(ThrowError::Running);
    }
    trash::delete(folder).map_err(|e| match e {
        // The error itself only shows its fields.
        trash::Error::FileSystem { path, source } => ThrowError::File { path, source },
        e => ThrowError::Trash(e),
    })
}

#[cfg(test)]
mod tests {
    use lycan_recording::format::CAPTURES;

    use super::*;

    #[test]
    fn a_running_recording_is_not_thrown_away() {
        let folder = std::env::temp_dir().join(format!("lycan-throw-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let captures = std::fs::File::create(folder.join(CAPTURES)).unwrap();
        captures.lock().unwrap();
        let why = throw_away(&folder).unwrap_err();
        assert!(folder.exists());
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(why.to_string(), "it is still running, so stop it first");
    }
}
