//! Finds recordings, and tells about them without loading them.

use std::cmp::Reverse;
use std::fs::{self, File, TryLockError};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use bytemuck::allocation::zeroed_vec;
use bytemuck::cast_slice_mut;

use crate::error::Error;
use crate::format::{CAPTURES, Capture, Entry, START};
use crate::packet::{HEAD, Packet, TAIL, find_all};
use crate::stored::check_start;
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

/// Returns the folder with all recordings, unless nobody knows where programs keep their data.
pub fn root() -> Option<PathBuf> {
    Some(dirs::data_dir()?.join("lycan").join("recordings"))
}

/// Tells about a recording without its captures.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outline {
    /// Is when the first capture was taken.
    pub begin: UnixTime,
    /// Is when the last one was taken.
    pub end: UnixTime,
    /// Are the names of all maps.
    pub maps: Vec<String>,
}

/// Returns when a recording was made, and on which maps.
///
/// Only its first and last packet are read for this, unless one of them is broken.
///
/// # Errors
///
/// Fails when the file can't be read, is no recording of this version, or has no capture.
pub fn outline(path: &Path) -> Result<Outline, Error> {
    let mut file = File::open(path)?;
    let size = file.metadata()?.len();
    let start = part(&mut file, 0, START.len() + HEAD, size)?;
    check_start(&start)?;
    let first = Packet::size(&start[START.len()..]).unwrap_or_default();
    let first = part(&mut file, START.len() as u64, first, size)?;
    let tail = part(&mut file, size.saturating_sub(TAIL as u64), TAIL, size)?;
    let last = tail.try_into().map_or(0, u32::from_le_bytes);
    let last = part(
        &mut file,
        size.saturating_sub(last.into()),
        last as usize,
        size,
    )?;
    let ends = Packet::read(&first).zip(Packet::read(&last));
    if let Some(((first, _), (last, _))) = ends {
        return Ok(Outline::new(&first, &last));
    }
    let bytes = fs::read(path)?;
    let (packets, _) = find_all(&bytes[START.len()..]);
    let ends = packets.first().zip(packets.last());
    let outline = ends.map(|(first, last)| Outline::new(first, last));
    outline.ok_or(Error::Empty)
}

impl Outline {
    fn new(first: &Packet, last: &Packet) -> Self {
        Outline {
            begin: first.times()[0],
            end: last.times()[1],
            maps: last.maps(),
        }
    }
}

/// Reads a part of a file with this size, as far as it is there.
fn part(file: &mut File, at: u64, count: usize, size: u64) -> io::Result<Vec<u8>> {
    let mut bytes = vec![0; (count as u64).min(size.saturating_sub(at)) as usize];
    file.seek(SeekFrom::Start(at))?;
    file.read_exact(&mut bytes)?;
    Ok(bytes)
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
