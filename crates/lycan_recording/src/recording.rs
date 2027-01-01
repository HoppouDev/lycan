//! Loads recordings.

use std::path::Path;
use std::{fs, io};

use crate::capture::Captures;
use crate::error::Error;
use crate::format::{CAPTURES, Capture, Entry, MAPS, NAMES, THING_NAMES, THINGS};
use crate::id::{MapId, PlayerId};
use crate::time::UnixTime;

/// Holds a whole recording in memory, which takes about 80 MB for each hour with 60 players.
#[derive(Debug, Default)]
pub struct Recording {
    captures: Captures,
    names: Vec<String>,
    maps: Vec<String>,
    begin: UnixTime,
}

impl Recording {
    /// Loads the recording in `folder`, up to its last whole capture.
    ///
    /// The recorder may still run, or may have been stopped in the middle of one.
    ///
    /// # Errors
    ///
    /// Fails when a file can't be read, or is no part of a recording.
    pub fn open(folder: &Path) -> Result<Self, Error> {
        let captures = Captures::open(&folder.join(CAPTURES))?;
        // A new name is written before its first capture, so all of them are there by now.
        let names = lines(&folder.join(NAMES))?;
        let maps = lines(&folder.join(MAPS))?;
        Ok(Recording::new(captures, names, maps))
    }

    /// Loads where animals, shells and swings were, each with its name, of which older recordings have none.
    ///
    /// # Errors
    ///
    /// Fails when a file can't be read, or is no part of a recording.
    pub fn open_things(folder: &Path) -> Result<Self, Error> {
        let captures = match Captures::open(&folder.join(THINGS)) {
            Err(Error::Read(e)) if e.kind() == io::ErrorKind::NotFound => {
                return Ok(Recording::default());
            }
            captures => captures?,
        };
        let names = lines(&folder.join(THING_NAMES))?;
        let maps = lines(&folder.join(MAPS))?;
        Ok(Recording::new(captures, names, maps))
    }

    /// Creates a recording that begins with the first of these captures.
    pub fn new(captures: Captures, names: Vec<String>, maps: Vec<String>) -> Self {
        let first = (!captures.is_empty()).then(|| captures.get(0).0.time());
        Recording {
            begin: first.unwrap_or_default(),
            captures,
            names,
            maps,
        }
    }

    /// Returns this recording with older captures in front, which don't change where it begins.
    ///
    /// Their players and maps need the ids of this recording.
    #[must_use]
    pub fn after(&self, older: &Captures) -> Self {
        Recording {
            captures: older.followed_by(&self.captures),
            names: self.names.clone(),
            maps: self.maps.clone(),
            begin: self.begin,
        }
    }

    /// Returns the time from which the moments of the recording count.
    pub fn begin(&self) -> UnixTime {
        self.begin
    }

    /// Returns the last capture, unless there is none.
    pub fn last(&self) -> Option<&Capture> {
        let last = self.len().checked_sub(1)?;
        Some(self.capture(last).0)
    }

    /// Counts the captures.
    pub fn len(&self) -> usize {
        self.captures.len()
    }

    /// Returns whether there is no capture.
    pub fn is_empty(&self) -> bool {
        self.captures.is_empty()
    }

    /// Returns the capture at `index` with everyone in it.
    ///
    /// # Panics
    ///
    /// Panics when there are not that many captures.
    #[inline]
    pub fn capture(&self, index: usize) -> (&Capture, &[Entry]) {
        self.captures.get(index)
    }

    /// Returns the last capture at or before a time, or the first one.
    pub fn find(&self, time: UnixTime) -> usize {
        self.captures.find(time)
    }

    /// Returns the name of each player at their id.
    pub fn names(&self) -> &[String] {
        &self.names
    }

    /// Returns the name of each map at its id.
    pub fn maps(&self) -> &[String] {
        &self.maps
    }

    /// Returns every player with a name.
    pub fn players(&self) -> impl Iterator<Item = PlayerId> {
        (0..self.names.len()).map_while(PlayerId::new)
    }

    /// Returns the id of the map with this name.
    pub fn map(&self, name: &str) -> Option<MapId> {
        MapId::new(self.maps.iter().position(|map| map == name)?)
    }
}

/// Returns the lines of a file.
pub(crate) fn lines(path: &Path) -> io::Result<Vec<String>> {
    let text = fs::read_to_string(path)?;
    Ok(text.lines().map(str::to_owned).collect())
}

#[cfg(test)]
mod tests {
    use std::fs::File;
    use std::path::PathBuf;

    use glam::Vec3;

    use super::*;
    use crate::folder::{is_running, times};
    use crate::samples::{captures, recording};

    /// Writes a recording with captures at these times, each with one player more than the last.
    fn write(name: &str, times: &[u64], cut: usize) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("lycan-{name}-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(MAPS), "pond\n").unwrap();
        fs::write(folder.join(NAMES), "me\nyou\nthem\n").unwrap();
        let players = [0, 1, 2].map(|player| (player, Vec3::ZERO));
        let samples = times.iter().zip(1..);
        let samples: Vec<_> = samples
            .map(|(time, count)| (*time, 0, &players[..count]))
            .collect();
        let captures = captures(&samples);
        let bytes = captures.as_bytes();
        fs::write(folder.join(CAPTURES), &bytes[..bytes.len() - cut]).unwrap();
        folder
    }

    #[test]
    fn a_recording_has_its_captures_and_names() {
        let folder = write("open", &[1000, 1050, 9000], 0);
        let recording = Recording::open(&folder).unwrap();
        let ends = times(&folder).unwrap();
        fs::remove_dir_all(&folder).unwrap();
        assert_eq!(ends, [1000, 9000].map(UnixTime::from_millis));
        assert_eq!(recording.len(), 3);
        let (capture, entries) = recording.capture(1);
        assert_eq!(capture.time(), UnixTime::from_millis(1050));
        let players = entries.iter().filter_map(Entry::player);
        assert_eq!(players.map(PlayerId::index).sum::<usize>(), 1);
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
        assert!(matches!(times(&folder), Err(Error::Empty)));
        fs::remove_dir_all(&folder).unwrap();
        assert!(matches!(Recording::open(&folder), Err(Error::Read(_))));
    }

    #[test]
    fn older_captures_come_first_and_leave_the_beginning() {
        let someone = [(0, Vec3::ZERO)];
        let old = captures(&[(1000, 0, &someone)]);
        let all = recording(&[(9000, 0, &someone)]).after(&old);
        assert_eq!((all.len(), all.begin()), (2, UnixTime::from_millis(9000)));
        let times = [0, 1].map(|index| all.capture(index).0.time().as_millis());
        assert_eq!(times, [1000, 9000]);
    }
}
