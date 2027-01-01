//! Puts captures together, and finds them again.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use bytemuck::allocation::zeroed_vec;
use bytemuck::{cast, cast_ref, cast_slice, cast_slice_mut};

use crate::error::Error;
use crate::format::{Capture, Entry};
use crate::id::MapId;
use crate::time::UnixTime;

/// Has whole captures in the order of time, in the way that a file has them.
#[derive(Clone, Debug, Default)]
pub struct Captures {
    /// Has captures and entries one after the other, because both have the same size.
    slots: Vec<Entry>,
    /// Is where each capture starts.
    starts: Vec<usize>,
}

impl Captures {
    /// Loads the captures of a file, without half a one at the end.
    ///
    /// # Errors
    ///
    /// Fails when the file can't be read, or when a capture does not start where the one before it ends.
    pub(crate) fn open(path: &Path) -> Result<Self, Error> {
        let mut file = File::open(path)?;
        let count = file.metadata()?.len() as usize / size_of::<Entry>();
        let mut slots: Vec<Entry> = zeroed_vec(count);
        file.read_exact(cast_slice_mut(&mut slots))?;
        Captures::read(slots)
    }

    /// Finds the captures in the slots of a file, without half a one at the end.
    ///
    /// # Errors
    ///
    /// Fails when a capture does not start where the one before it ends.
    pub(crate) fn read(mut slots: Vec<Entry>) -> Result<Self, Error> {
        let mut starts = Vec::new();
        let mut at = 0;
        while let Some(slot) = slots.get(at) {
            let capture = Capture::starting(slot).ok_or(Error::Misplaced)?;
            let end = at + 1 + capture.players() as usize;
            if end > slots.len() {
                break;
            }
            starts.push(at);
            at = end;
        }
        slots.truncate(at);
        Ok(Captures { slots, starts })
    }

    /// Adds a capture of everyone on a map, which must not be earlier than the last one.
    pub fn push(&mut self, time: UnixTime, map: MapId, entries: impl IntoIterator<Item = Entry>) {
        let start = self.slots.len();
        self.slots.push(cast(Capture::new(time, map, 0)));
        self.slots.extend(entries);
        let players = self.slots.len() - start - 1;
        self.slots[start] = cast(Capture::new(time, map, players as u32));
        self.starts.push(start);
    }

    /// Adds later captures at the end.
    pub fn append(&mut self, later: &Captures) {
        let end = self.slots.len();
        self.starts
            .extend(later.starts.iter().map(|start| end + start));
        self.slots.extend_from_slice(&later.slots);
    }

    /// Returns these captures and later ones, for which there is only a single allocation.
    #[must_use]
    pub(crate) fn followed_by(&self, later: &Captures) -> Self {
        let end = self.slots.len();
        let starts = later.starts.iter().map(|start| end + start);
        Captures {
            slots: [&*self.slots, &later.slots].concat(),
            starts: self.starts.iter().copied().chain(starts).collect(),
        }
    }

    /// Removes all captures, but keeps their memory for others.
    pub fn clear(&mut self) {
        self.slots.clear();
        self.starts.clear();
    }

    /// Removes the captures before the one at a time.
    pub fn forget_before(&mut self, time: UnixTime) {
        let first = self.find(time);
        let Some(&end) = self.starts.get(first) else {
            return;
        };
        self.slots.drain(..end);
        self.starts.drain(..first);
        self.starts.iter_mut().for_each(|start| *start -= end);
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
    ///
    /// # Panics
    ///
    /// Panics when there are not that many captures.
    #[inline]
    pub fn get(&self, index: usize) -> (&Capture, &[Entry]) {
        let start = self.starts[index];
        let capture: &Capture = cast_ref(&self.slots[start]);
        let entries = start + 1..start + 1 + capture.players() as usize;
        (capture, &self.slots[entries])
    }

    /// Returns the last capture at or before a time, or the first one.
    pub fn find(&self, time: UnixTime) -> usize {
        let is_before = |start: &usize| {
            let capture: &Capture = cast_ref(&self.slots[*start]);
            capture.time() <= time
        };
        self.starts.partition_point(is_before).saturating_sub(1)
    }

    /// Returns the bytes that a file has for these captures.
    pub fn as_bytes(&self) -> &[u8] {
        cast_slice(&self.slots)
    }
}

#[cfg(test)]
mod tests {
    use glam::Vec3;

    use super::*;
    use crate::id::PlayerId;

    /// Returns captures at these times, each with one player more than the last.
    fn captures(times: &[u64]) -> Captures {
        let mut captures = Captures::default();
        for (&time, players) in times.iter().zip(1..) {
            let entries = (0..players).map(|player| {
                let player = PlayerId::from(player);
                Entry::new(player, Vec3::ZERO, 0.0)
            });
            captures.push(UnixTime::from_millis(time), MapId::default(), entries);
        }
        captures
    }

    #[test]
    fn a_time_belongs_to_the_capture_before_it() {
        let captures = captures(&[1000, 1050, 9000]);
        let times = [0, 1000, 1049, 1050, 8999, 9000, u64::MAX].map(UnixTime::from_millis);
        assert_eq!(times.map(|time| captures.find(time)), [0, 0, 0, 1, 1, 2, 2]);
    }

    #[test]
    fn captures_can_come_and_go_while_others_stay_in_place() {
        let mut recent = Captures::default();
        recent.forget_before(UnixTime::default());
        recent.append(&captures(&[1000, 1050]));
        recent.append(&captures(&[1100, 1150, 1200]));
        recent.forget_before(UnixTime::from_millis(1060));
        assert_eq!(recent.len(), 4);
        let (capture, entries) = recent.get(3);
        assert_eq!(capture.time(), UnixTime::from_millis(1200));
        assert_eq!(entries.len(), 3);
        recent.forget_before(UnixTime::MAX);
        assert_eq!(recent.get(0).0.time(), UnixTime::from_millis(1200));
    }

    #[test]
    fn slots_give_the_same_captures_again() {
        let written = captures(&[1000, 1050, 1100]);
        let read = Captures::read(written.slots.clone()).unwrap();
        assert_eq!(read.starts, written.starts);
        assert_eq!(read.as_bytes(), written.as_bytes());
    }
}
