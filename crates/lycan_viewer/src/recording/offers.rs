//! Finds recordings that can be opened, and throws them away.

use std::io;
use std::path::{Path, PathBuf};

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
    pub(crate) path: PathBuf,
    pub(crate) map: MapChoice,
    /// Is set when the recording has other maps as well.
    pub(crate) is_part: bool,
    pub(crate) map_name: String,
    /// Are when the first and the last capture were taken.
    pub(crate) times: [UnixTime; 2],
}

/// Returns every recording with something in it, the newest first.
pub(crate) fn offers() -> Vec<Offer> {
    let maps = |path: PathBuf| {
        // A recording without any capture has nothing to show.
        let outline = folder::outline(&path).ok()?;
        let is_part = outline.maps.len() > 1;
        let offer = move |(map, map_name): (u32, String)| Offer {
            path: path.clone(),
            map: MapChoice::One(map.into()),
            is_part,
            map_name,
            times: [outline.begin, outline.end],
        };
        Some((0..).zip(outline.maps).map(offer).collect::<Vec<_>>())
    };
    folder::all()
        .into_iter()
        .filter_map(maps)
        .flatten()
        .collect()
}

/// Moves a recording to the trash of the desktop, from which it can come back.
pub(crate) fn throw_away(path: &Path) -> Result<(), ThrowError> {
    if folder::is_running(path)? {
        return Err(ThrowError::Running);
    }
    trash::delete(path).map_err(|e| match e {
        // The error itself only shows its fields.
        trash::Error::FileSystem { path, source } => ThrowError::File { path, source },
        e => ThrowError::Trash(e),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_running_recording_is_not_thrown_away() {
        let path = std::env::temp_dir().join(format!("lycan-throw-{}", std::process::id()));
        let recorder = std::fs::File::create(&path).unwrap();
        recorder.lock().unwrap();
        let why = throw_away(&path).unwrap_err();
        assert!(path.exists());
        std::fs::remove_file(&path).unwrap();
        assert_eq!(why.to_string(), "it is still running, so stop it first");
    }
}
