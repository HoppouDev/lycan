//! Finds recordings, and tells about them without loading them.

use std::cmp::Reverse;
use std::fs::{self, File, TryLockError};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::error::Error;
use crate::format::{ENDING, START};
use crate::packet::{HEAD, Packet, TAIL, find_all};
use crate::stored::check_start;
use crate::time::UnixTime;

/// Returns the folder with all recordings, which may not be there yet.
///
/// # Errors
///
/// Fails when nobody knows where programs of the user keep their data.
pub fn root() -> io::Result<PathBuf> {
    let data = dirs::data_dir().ok_or_else(|| io::Error::other("there is no home folder"))?;
    Ok(data.join("lycan").join("recordings"))
}

/// Returns the path of a recording that starts at a time.
///
/// # Errors
///
/// Fails when nobody knows where programs of the user keep their data.
pub fn path(started: UnixTime) -> io::Result<PathBuf> {
    let name = started.since_epoch().as_secs().to_string();
    Ok(root()?.join(name).with_extension(ENDING))
}

/// Returns when the recording in a file was started, or nothing for other files.
pub fn started(path: &Path) -> Option<UnixTime> {
    let seconds = path.file_stem()?.to_str()?.parse().ok()?;
    (path.extension()? == ENDING).then(|| Duration::from_secs(seconds).into())
}

/// Returns the files of all recordings, the newest first.
pub fn all() -> Vec<PathBuf> {
    root().map(|root| all_in(&root)).unwrap_or_default()
}

fn all_in(root: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(root).into_iter().flatten().flatten();
    let mut paths: Vec<PathBuf> = entries.map(|entry| entry.path()).collect();
    paths.retain(|path| started(path).is_some());
    paths.sort_by_key(|path| Reverse(started(path)));
    paths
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

/// Returns whether a recorder still writes to a recording, which it locks.
///
/// # Errors
///
/// Fails when the file can't be read or locked.
pub fn is_running(path: &Path) -> io::Result<bool> {
    match File::open(path)?.try_lock_shared() {
        Ok(()) => Ok(false),
        Err(TryLockError::WouldBlock) => Ok(true),
        Err(TryLockError::Error(e)) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_file_comes_first_and_others_are_no_recordings() {
        let root = std::env::temp_dir().join(format!("lycan-files-{}", std::process::id()));
        fs::create_dir_all(root.join("7")).unwrap();
        for name in ["9.lycan", "10.lycan", "notes.lycan", "11.part", "8.lycan"] {
            fs::write(root.join(name), "").unwrap();
        }
        let found = all_in(&root);
        fs::remove_dir_all(&root).unwrap();
        let names = ["10.lycan", "9.lycan", "8.lycan"];
        assert_eq!(found, names.map(|name| root.join(name)));
        assert_eq!(all_in(&root), Vec::<PathBuf>::new());
    }

    #[test]
    fn a_recording_runs_while_it_is_locked() {
        let path = std::env::temp_dir().join(format!("lycan-running-{}", std::process::id()));
        let recorder = File::create(&path).unwrap();
        recorder.lock().unwrap();
        assert!(is_running(&path).unwrap());
        drop(recorder);
        assert!(!is_running(&path).unwrap());
        fs::remove_file(&path).unwrap();
    }
}
