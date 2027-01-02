//! Puts captures together, and finds them again.

use bytemuck::{cast, cast_ref, cast_slice};

use crate::error::Error;
use crate::format::{Capture, Entry};
use crate::id::MapId;
use crate::steps::SLOW;
use crate::time::UnixTime;

/// Has whole captures in the order of time, as slots of the same size.
#[derive(Clone, Debug, Default)]
pub struct Captures {
    /// Has captures and entries one after the other, because both have the same size.
    slots: Vec<Entry>,
    /// Is where each capture starts.
    starts: Vec<usize>,
}

impl Captures {
    /// Finds the captures in some slots, without half a one at the end.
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

    /// Removes captures in which the game had not moved on since the one before.
    ///
    /// People would stop and go on again all the time with them.
    /// Those of a longer pause stay, because then everybody really stood still.
    pub fn skip_repeats(&mut self) {
        let mut kept: Vec<usize> = Vec::with_capacity(self.starts.len());
        // Counts those up to the last change, as which the first capture counts too.
        let mut changed = 0_usize;
        for index in 0..self.starts.len() {
            if index == 0 || !self.repeats(index) {
                let time = self.get(index).0.time();
                let last = changed
                    .checked_sub(1)
                    .map(|last| self.get(kept[last]).0.time());
                if last.is_some_and(|last| time.since(last) <= SLOW) {
                    kept.truncate(changed);
                }
                changed = kept.len() + 1;
            }
            kept.push(index);
        }
        let mut end = 0;
        let starts = kept.into_iter().map(|index| {
            let (start, size) = (self.starts[index], 1 + self.get(index).1.len());
            self.slots.copy_within(start..start + size, end);
            end += size;
            end - size
        });
        self.starts = starts.collect();
        self.slots.truncate(end);
    }

    /// Returns whether everybody is the same in a capture as in the one before.
    fn repeats(&self, index: usize) -> bool {
        let [(before, old), (now, new)] = [index - 1, index].map(|index| self.get(index));
        before.map() == now.map() && cast_slice::<_, u8>(old) == cast_slice::<_, u8>(new)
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

    /// Returns the bytes of all slots.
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
    fn only_repeats_of_a_slow_game_are_skipped() {
        // Has the time of each capture, where the first of two people is then, and whether it stays.
        let looks = [
            (0, 0.0, true),
            (50, 0.0, false),
            (100, 1.0, true),
            (150, 1.0, false),
            (200, 1.0, false),
            (250, 2.0, true),
            (300, 3.0, true),
            // This is longer than any slow game needs.
            (350, 3.0, true),
            (400, 3.0, true),
            (450, 3.0, true),
            (500, 4.0, true),
            (550, 4.0, true),
        ];
        let mut captures = Captures::default();
        for (time, x, _) in looks {
            let people = [(3, x), (7, 9.0)];
            let people = people.map(|(id, x)| Entry::new(PlayerId::from(id), Vec3::X * x, 0.0));
            captures.push(UnixTime::from_millis(time), MapId::default(), people);
        }
        captures.skip_repeats();
        let found = (0..captures.len()).map(|index| {
            let (capture, entries) = captures.get(index);
            assert_eq!(entries.len(), 2);
            (capture.time().as_millis(), entries[0])
        });
        let expected = looks.iter().filter(|(.., stays)| *stays);
        let expected = expected.map(|(time, x, _)| {
            let entry = Entry::new(PlayerId::from(3), Vec3::X * *x, 0.0);
            (*time, entry)
        });
        assert_eq!(found.collect::<Vec<_>>(), expected.collect::<Vec<_>>());
        assert_eq!(captures.as_bytes().len(), 9 * 3 * size_of::<Entry>());
    }

    #[test]
    fn whoever_comes_or_changes_the_map_is_no_repeat() {
        let mut more = captures(&[1000, 1050, 1100]);
        more.skip_repeats();
        assert_eq!(more.len(), 3);
        let mut other = Captures::default();
        for (time, map) in [(1000, 0), (1050, 1), (1100, 0)] {
            other.push(UnixTime::from_millis(time), map.into(), []);
        }
        other.skip_repeats();
        assert_eq!(other.len(), 3);
        let mut nothing = Captures::default();
        nothing.skip_repeats();
        assert!(nothing.is_empty());
    }

    #[test]
    fn slots_give_the_same_captures_again() {
        let written = captures(&[1000, 1050, 1100]);
        let read = Captures::read(written.slots.clone()).unwrap();
        assert_eq!(read.starts, written.starts);
        assert_eq!(read.as_bytes(), written.as_bytes());
    }
}
