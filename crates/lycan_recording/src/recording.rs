//! Finds and loads recordings.

use std::cmp::Reverse;
use std::fs::{self, File, TryLockError};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use bytemuck::allocation::zeroed_vec;
use bytemuck::{cast_ref, cast_slice_mut};

use crate::format::{CAPTURES, Capture, Entry, MAPS, MARKER, NAMES};

/// Returns the folders of all recordings in `root`, the newest first.
pub fn folders(root: &Path) -> Vec<PathBuf> {
    let started = |path: &Path| path.file_name()?.to_str()?.parse::<u64>().ok();
    let entries = fs::read_dir(root).into_iter().flatten().flatten();
    let mut folders: Vec<PathBuf> = entries.map(|entry| entry.path()).collect();
    folders.retain(|path| started(path).is_some());
    folders.sort_by_key(|path| Reverse(started(path)));
    folders
}

/// Returns the unix times of the first and the last capture in milliseconds.
///
/// This does not load the recording.
///
/// # Errors
///
/// Fails when the file can't be read, or has no capture at its start.
pub fn times(folder: &Path) -> io::Result<[u64; 2]> {
    let mut file = File::open(folder.join(CAPTURES))?;
    let size = size_of::<Entry>() as u64;
    let count = file.metadata()?.len() / size;
    let time = |slot: &Entry| {
        let capture: &Capture = cast_ref(slot);
        (capture.marker == MARKER).then_some(capture.unix_ms)
    };
    let mut slots: Vec<Entry> = zeroed_vec(count.min(MOST_PLAYERS) as usize);
    file.read_exact(cast_slice_mut(&mut slots))?;
    let first = slots.first().and_then(time);
    file.seek(SeekFrom::Start((count - slots.len() as u64) * size))?;
    file.read_exact(cast_slice_mut(&mut slots))?;
    let last = slots.iter().rev().find_map(time);
    let times = first.zip(last).map(|(first, last)| [first, last]);
    times.ok_or_else(|| io::Error::other("there is no capture"))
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

/// Is more than any server has, so that this many slots always contain a capture.
const MOST_PLAYERS: u64 = 1024;

/// Holds a whole recording in memory, which takes about 80 MB for each hour with 60 players.
#[derive(Debug, Default)]
pub struct Recording {
    /// Has captures and entries in the order of the file, because both have the same size.
    slots: Vec<Entry>,
    /// Is where each capture starts, in the order of time.
    starts: Vec<usize>,
    names: Vec<String>,
    maps: Vec<String>,
    begin: u64,
}

impl Recording {
    /// Loads the recording in `folder`, up to its last whole capture.
    ///
    /// The recorder may still run, or may have been stopped in the middle of one.
    ///
    /// # Errors
    ///
    /// Fails when a file can't be read, or is no part of a recording.
    pub fn open(folder: &Path) -> io::Result<Self> {
        let mut file = File::open(folder.join(CAPTURES))?;
        let count = file.metadata()?.len() as usize / size_of::<Entry>();
        let mut slots: Vec<Entry> = zeroed_vec(count);
        file.read_exact(cast_slice_mut(&mut slots))?;
        // A new name is written before its first capture, so all of them are there by now.
        let lines = |name| -> io::Result<Vec<String>> {
            let text = fs::read_to_string(folder.join(name))?;
            Ok(text.lines().map(str::to_owned).collect())
        };
        Recording::new(slots, lines(NAMES)?, lines(MAPS)?)
    }

    /// Returns a recording with these slots, where captures have the shape of entries.
    ///
    /// # Errors
    ///
    /// Fails when a capture does not start where the one before it ends.
    pub fn new(slots: Vec<Entry>, names: Vec<String>, maps: Vec<String>) -> io::Result<Self> {
        let starts = starts(&slots)?;
        let first = starts.first();
        let begin = first.map_or(0, |start| cast_ref::<_, Capture>(&slots[*start]).unix_ms);
        Ok(Recording {
            slots,
            starts,
            names,
            maps,
            begin,
        })
    }

    /// Returns this recording with older captures in front, which don't change where it begins.
    ///
    /// Their players and maps need the ids of this recording.
    ///
    /// # Errors
    ///
    /// Fails when an older capture does not start where the one before it ends.
    pub fn after(&self, older: &[Entry]) -> io::Result<Self> {
        let slots = [older, &self.slots].concat();
        let all = Recording::new(slots, self.names.clone(), self.maps.clone())?;
        Ok(Recording {
            begin: self.begin,
            ..all
        })
    }

    /// Adds captures at the end.
    ///
    /// # Errors
    ///
    /// Fails when they are no captures.
    pub fn push(&mut self, slots: &[Entry]) -> io::Result<()> {
        let end = self.slots.len();
        let starts = starts(slots)?;
        self.starts.extend(starts.iter().map(|start| end + start));
        self.slots.extend_from_slice(slots);
        Ok(())
    }

    /// Removes the captures before a unix time in milliseconds, but always keeps the last one.
    pub fn forget_before(&mut self, unix_ms: u64) {
        let first = self.find(unix_ms);
        let Some(&end) = self.starts.get(first) else {
            return;
        };
        self.slots.drain(..end);
        self.starts.drain(..first);
        self.starts.iter_mut().for_each(|start| *start -= end);
    }

    /// Returns the unix time in milliseconds from which the moments of the recording count.
    pub fn begin(&self) -> u64 {
        self.begin
    }

    /// Counts the captures.
    pub fn len(&self) -> usize {
        self.starts.len()
    }

    /// Returns whether there is no capture.
    pub fn is_empty(&self) -> bool {
        self.starts.is_empty()
    }

    /// Returns the capture at `index` with everyone in it.
    pub fn capture(&self, index: usize) -> (&Capture, &[Entry]) {
        let start = self.starts[index];
        let capture: &Capture = cast_ref(&self.slots[start]);
        let entries = start + 1..start + 1 + capture.players as usize;
        (capture, &self.slots[entries])
    }

    /// Returns the last capture at or before a unix time in milliseconds, or the first one.
    pub fn find(&self, unix_ms: u64) -> usize {
        let is_before =
            |start: &usize| cast_ref::<_, Capture>(&self.slots[*start]).unix_ms <= unix_ms;
        self.starts.partition_point(is_before).saturating_sub(1)
    }

    /// Returns the name of each player at their id.
    pub fn names(&self) -> &[String] {
        &self.names
    }

    /// Returns the name of each map at its id.
    pub fn maps(&self) -> &[String] {
        &self.maps
    }
}

/// Returns where each whole capture starts.
fn starts(slots: &[Entry]) -> io::Result<Vec<usize>> {
    let mut starts = Vec::new();
    let mut at = 0;
    while let Some(slot) = slots.get(at) {
        let capture: &Capture = cast_ref(slot);
        if capture.marker != MARKER {
            return Err(io::Error::other("a capture does not start where it should"));
        }
        let end = at + 1 + capture.players as usize;
        if end > slots.len() {
            break;
        }
        starts.push(at);
        at = end;
    }
    Ok(starts)
}

#[cfg(test)]
mod tests {
    use bytemuck::bytes_of;

    use super::*;

    /// Writes a recording with captures at these times, each with one player more than the last.
    fn write(name: &str, times: &[u64], cut: usize) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("lycan-{name}-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(MAPS), "pond\n").unwrap();
        fs::write(folder.join(NAMES), "me\nyou\nthem\n").unwrap();
        let mut bytes = Vec::new();
        for (&unix_ms, players) in times.iter().zip(1..) {
            bytes.extend_from_slice(bytes_of(&Capture {
                marker: MARKER,
                unix_ms,
                players,
                map: 0,
            }));
            for player in 0..players as i32 {
                let x = player as f32;
                bytes.extend_from_slice(bytes_of(&Entry {
                    player,
                    x,
                    y: 0.0,
                    z: 0.0,
                    r: 0.0,
                }));
            }
        }
        bytes.truncate(bytes.len() - cut);
        fs::write(folder.join(CAPTURES), bytes).unwrap();
        folder
    }

    #[test]
    fn a_moment_belongs_to_the_capture_before_it() {
        let folder = write("find", &[1000, 1050, 9000], 0);
        let recording = Recording::open(&folder).unwrap();
        assert_eq!(times(&folder).unwrap(), [1000, 9000]);
        fs::remove_dir_all(&folder).unwrap();
        assert_eq!(recording.len(), 3);
        let found = [0, 1000, 1049, 1050, 8999, 9000, u64::MAX].map(|time| recording.find(time));
        assert_eq!(found, [0, 0, 0, 1, 1, 2, 2]);
        let (capture, entries) = recording.capture(1);
        assert_eq!({ capture.unix_ms }, 1050);
        assert_eq!(entries.iter().map(|entry| entry.player).sum::<i32>(), 1);
        assert_eq!(recording.names(), ["me", "you", "them"]);
        assert_eq!(recording.maps(), ["pond"]);
    }

    #[test]
    fn a_recording_runs_while_its_captures_are_locked() {
        let folder = write("running", &[1000], 0);
        let recorder = File::open(folder.join(CAPTURES)).unwrap();
        recorder.lock().unwrap();
        assert!(is_running(&folder).unwrap());
        drop(recorder);
        assert!(!is_running(&folder).unwrap());
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_capture_that_was_cut_off_is_left_out() {
        for cut in [1, 20, 59, 60] {
            let folder = write("cut", &[1000, 1050, 1100], cut);
            let recording = Recording::open(&folder).unwrap();
            fs::remove_dir_all(&folder).unwrap();
            assert_eq!(recording.len(), 2, "without {cut} bytes");
        }
    }

    #[test]
    fn other_files_are_no_recordings() {
        let folder = write("other", &[1000], 0);
        fs::write(folder.join(CAPTURES), [7; 40]).unwrap();
        let error = Recording::open(&folder).unwrap_err();
        assert_eq!(
            error.to_string(),
            "a capture does not start where it should"
        );
        fs::write(folder.join(CAPTURES), []).unwrap();
        assert!(Recording::open(&folder).unwrap().is_empty());
        assert!(times(&folder).is_err());
        fs::remove_dir_all(&folder).unwrap();
        assert!(Recording::open(&folder).is_err());
    }

    #[test]
    fn the_newest_folder_comes_first_and_others_are_no_recordings() {
        let root = std::env::temp_dir().join(format!("lycan-folders-{}", std::process::id()));
        for name in ["9", "10", "notes", "8"] {
            fs::create_dir_all(root.join(name)).unwrap();
        }
        let found = folders(&root);
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(found, ["10", "9", "8"].map(|name| root.join(name)));
        assert_eq!(folders(&root), Vec::<PathBuf>::new());
    }

    #[test]
    fn older_captures_come_first_and_leave_the_beginning() {
        let folders = [("old", 1000), ("new", 9000)].map(|(name, time)| write(name, &[time], 0));
        let [old, new] = folders
            .each_ref()
            .map(|folder| Recording::open(folder).unwrap());
        for folder in &folders {
            fs::remove_dir_all(folder).unwrap();
        }
        let all = new.after(&old.slots).unwrap();
        assert_eq!((all.len(), all.begin()), (2, 9000));
        assert_eq!({ all.capture(0).0.unix_ms }, 1000);
    }

    #[test]
    fn captures_can_come_and_go_while_others_stay_in_place() {
        let folder = write("push", &[1000, 1050, 1100], 0);
        let all = Recording::open(&folder).unwrap();
        fs::remove_dir_all(&folder).unwrap();
        let mut recent = Recording::new(Vec::new(), Vec::new(), Vec::new()).unwrap();
        recent.forget_before(0);
        for index in 0..all.len() {
            let end = all
                .starts
                .get(index + 1)
                .unwrap_or(&all.slots.len())
                .to_owned();
            recent.push(&all.slots[all.starts[index]..end]).unwrap();
        }
        recent.forget_before(1060);
        assert_eq!(recent.len(), 2);
        let (capture, entries) = recent.capture(1);
        assert_eq!(({ capture.unix_ms }, entries.len()), (1100, 3));
        recent.forget_before(u64::MAX);
        assert_eq!({ recent.capture(0).0.unix_ms }, 1100);
    }
}
