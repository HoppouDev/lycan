//! Finds recordings, and tells about them without loading them.

use std::cmp::Reverse;
use std::fs::{self, File, TryLockError};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use bytemuck::allocation::zeroed_vec;
use bytemuck::cast_slice_mut;

use crate::error::Error;
use crate::format::{CAPTURES, Capture, Entry};
use crate::time::UnixTime;

/// Is more than any server has, so that this many slots always contain a capture.
const MOST_PLAYERS: u64 = 1024;

/// Returns the folders of all recordings in `root`, the newest first.
pub fn all(root: &Path) -> Vec<PathBuf> {
    let started = |path: &Path| path.file_name()?.to_str()?.parse::<u64>().ok();
    let entries = fs::read_dir(root).into_iter().flatten().flatten();
    let mut folders: Vec<PathBuf> = entries.map(|entry| entry.path()).collect();
    folders.retain(|path| started(path).is_some());
    folders.sort_by_key(|path| Reverse(started(path)));
    folders
}

/// Returns when the first and the last capture of the recording in `folder` were taken.
///
/// # Errors
///
/// Fails when the file can't be read, or has no capture at its start.
pub fn times(folder: &Path) -> Result<[UnixTime; 2], Error> {
    let mut file = File::open(folder.join(CAPTURES))?;
    let size = size_of::<Entry>() as u64;
    let count = file.metadata()?.len() / size;
    let time = |slot: &Entry| Capture::starting(slot).map(Capture::time);
    let mut slots: Vec<Entry> = zeroed_vec(count.min(MOST_PLAYERS) as usize);
    file.read_exact(cast_slice_mut(&mut slots))?;
    let first = slots.first().and_then(time);
    file.seek(SeekFrom::Start((count - slots.len() as u64) * size))?;
    file.read_exact(cast_slice_mut(&mut slots))?;
    let last = slots.iter().rev().find_map(time);
    let times = first.zip(last).map(|(first, last)| [first, last]);
    times.ok_or(Error::Empty)
}

/// Returns whether a recorder still writes to the recording in `folder`, which locks its captures.
///
/// # Errors
///
/// Fails when the file can't be read or locked.
pub fn is_running(folder: &Path) -> io::Result<bool> {
    match File::open(folder.join(CAPTURES))?.try_lock_shared() {
        Ok(()) => Ok(false),
        Err(TryLockError::WouldBlock) => Ok(true),
        Err(TryLockError::Error(e)) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_folder_comes_first_and_others_are_no_recordings() {
        let root = std::env::temp_dir().join(format!("lycan-folders-{}", std::process::id()));
        for name in ["9", "10", "notes", "8"] {
            fs::create_dir_all(root.join(name)).unwrap();
        }
        let found = all(&root);
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(found, ["10", "9", "8"].map(|name| root.join(name)));
        assert_eq!(all(&root), Vec::<PathBuf>::new());
    }
}
