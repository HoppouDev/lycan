//! Goes through a recording and what came after it in the running game.

use std::sync::{Mutex, MutexGuard, PoisonError};

use lycan_recording::format::{Capture, Entry};
use lycan_recording::{Captures, Recording, UnixTime};

/// Has the captures of a recording, and then those that came after it in the running game.
#[derive(Debug)]
pub(crate) struct AllCaptures<'a> {
    recording: &'a Recording,
    recent: Option<MutexGuard<'a, Captures>>,
    /// Counts the recent captures that the recording has as well.
    known: usize,
}

impl<'a> AllCaptures<'a> {
    /// Puts recent captures after a recording that ends at the time `last`.
    pub(super) fn new(
        recording: &'a Recording,
        last: UnixTime,
        recent: Option<&'a Mutex<Captures>>,
    ) -> Self {
        let recent = recent.map(|recent| recent.lock().unwrap_or_else(PoisonError::into_inner));
        let known = recent.as_ref().map_or(0, |recent| {
            let times = (0..recent.len()).map(|index| recent.get(index).0.time());
            times.take_while(|time| *time <= last).count()
        });
        AllCaptures {
            recording,
            recent,
            known,
        }
    }

    pub(crate) fn len(&self) -> usize {
        let recent = self.recent.as_ref().map_or(0, |recent| recent.len());
        self.recording.len() + recent - self.known
    }

    pub(crate) fn capture(&self, index: usize) -> (&Capture, &[Entry]) {
        match (index.checked_sub(self.recording.len()), &self.recent) {
            (Some(index), Some(recent)) => recent.get(index + self.known),
            _ => self.recording.capture(index),
        }
    }

    /// Returns the last capture at or before a time, or the first one.
    pub(crate) fn find(&self, time: UnixTime) -> usize {
        match &self.recent {
            Some(recent)
                if self.known < recent.len() && recent.get(self.known).0.time() <= time =>
            {
                self.recording.len() + recent.find(time) - self.known
            }
            _ => self.recording.find(time),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use bevy::math::Vec3;
    use lycan_recording::MapId;
    use lycan_recording::samples::recording;

    use super::*;
    use crate::playback::everyone;
    use crate::recording::live::samples::live;
    use crate::recording::{Live, Opened, Outfits};

    #[test]
    fn people_move_on_between_two_summaries() {
        let places: Vec<_> = (0..4).map(|x| [(0, Vec3::X * x as f32)]).collect();
        let captures: Vec<_> = (0..)
            .zip(&places)
            .map(|(index, place)| (1000 + index * 50, 0, &place[..]))
            .collect();
        // The summary has two of the captures, and the recent ones overlap it.
        let summed = Arc::new(recording(&captures[..2]));
        let game = Live {
            time: UnixTime::from_millis(1050),
            ..live(&captures[1..])
        };
        let opened = Opened::follow(summed, MapId::default(), game, Outfits::default()).unwrap();
        assert_eq!(opened.captures().len(), 4);
        for (millis, x) in [(25, 0.5), (75, 1.5), (125, 2.5), (150, 3.0)] {
            let place = everyone(&opened, Duration::from_millis(millis))[0].place;
            assert!((place.x - x).abs() < 1e-3, "{place} at {millis}");
        }
        assert_eq!(opened.edge(), Duration::from_millis(150));
        assert_eq!(opened.known(opened.edge()).as_millis(), 50);
    }
}
