//! Has recordings in memory.

use crate::capture::Captures;
use crate::format::{Capture, Entry};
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

    /// Returns this recording without captures in which the game had not moved on, as [`Captures::skip_repeats`] finds them.
    #[must_use]
    pub fn without_repeats(mut self) -> Self {
        self.captures.skip_repeats();
        self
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

#[cfg(test)]
mod tests {
    use glam::Vec3;

    use super::*;
    use crate::samples::{captures, recording};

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
