//! Has the recording that is shown, or the running game.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use bevy::prelude::*;
use icu_normalizer::ComposingNormalizerBorrowed;
use lycan::clock::unix_time;
use lycan_recording::{MapId, Moment, PlayerId, Recording, Stored, UnixTime};
use thiserror::Error;

use super::captures::AllCaptures;
use super::diary::Diary;
use super::live::{DELAY, Live, Place};
use super::motions::Motions;
use super::outfits::Outfits;
use super::sums::{main_map, online, present};
use crate::text::{date, readable};

/// Starts the name of everyone in Mouse Fishing, where it says nothing.
const PREFIX: &str = "Player - ";

/// Tells why a recording can't be shown.
#[derive(Debug, Error)]
pub(crate) enum Error {
    #[error(transparent)]
    Read(#[from] lycan_recording::Error),
    #[error("nobody was recorded yet")]
    Nobody,
}

/// Says which map of a recording to show.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum MapChoice {
    /// Is the one with the most time.
    Longest,
    One(MapId),
}

/// Is the recording that is shown, or the running game.
#[derive(Debug, Resource)]
pub(crate) struct Opened {
    /// Is empty for the running game.
    pub(crate) path: PathBuf,
    pub(crate) recording: Arc<Recording>,
    /// Is the map that is shown, because maps share the same places.
    pub(crate) map: MapId,
    /// Is the time of the first capture.
    pub(crate) begin: UnixTime,
    /// Is the last moment that can be shown.
    pub(crate) end: Moment,
    /// Is the moment of the last capture, which is earlier than the end when nobody is there.
    last: Moment,
    /// Has everyone's name, or a note when nobody can see any of it.
    names: Vec<String>,
    /// Has the time that each player was on the map, with their id.
    pub(crate) present: Vec<(PlayerId, Duration)>,
    /// Knows who was there when.
    pub(crate) diary: Diary,
    outfits: Outfits,
    /// Grows on its own in the running game.
    motions: Arc<Mutex<Motions>>,
    /// Has how many people were online in the middle of each part of the time.
    pub(crate) online: Vec<f32>,
    /// Is missing for a recording from the disk.
    pub(crate) live: Option<Live>,
}

impl Opened {
    /// Opens a recording from the disk.
    pub(crate) fn open(path: PathBuf, map: MapChoice) -> Result<Self, Error> {
        let stored = Stored::open(&path)?;
        let recording = stored.recording()?.without_repeats();
        let lost = stored.lost();
        if lost > 0 {
            warn!("{lost} bytes of {} can't be read", path.display());
        }
        let map = match map {
            MapChoice::Longest => main_map(&recording),
            MapChoice::One(map) => map,
        };
        Opened::read(path, Ok(stored), Arc::new(recording), map)
    }

    /// Sums up a map of a recording.
    pub(crate) fn new(path: PathBuf, recording: Arc<Recording>, map: MapId) -> Result<Self, Error> {
        let stored = Stored::open(&path);
        Opened::read(path, stored, recording, map)
    }

    fn read(
        path: PathBuf,
        stored: Result<Stored, lycan_recording::Error>,
        recording: Arc<Recording>,
        map: MapId,
    ) -> Result<Self, Error> {
        let last = recording.last().ok_or(Error::Nobody)?.time();
        // Nobody has to miss a whole recording because of clothes and animations.
        let (changes, things) = stored
            .and_then(|stored| Ok((stored.changes()?, stored.things()?)))
            .inspect_err(|e| warn!("Can't read what changed in {}: {e}", path.display()))
            .unwrap_or_default();
        Ok(Opened {
            outfits: Outfits::read(&changes),
            motions: Arc::new(Mutex::new(Motions::read(&changes, &things, map))),
            ..Opened::sum_up(path, recording, map, last)
        })
    }

    /// Sums up what happened in the running game so far.
    pub(crate) fn follow(
        recording: Arc<Recording>,
        map: MapId,
        live: Live,
        outfits: Outfits,
    ) -> Result<Self, Error> {
        let last = recording.last().ok_or(Error::Nobody)?.time();
        // In the running game, time goes on when nobody is there.
        let end = last.max(live.time);
        Ok(Opened {
            motions: Arc::clone(&live.motions),
            live: Some(live),
            outfits,
            ..Opened::sum_up(PathBuf::new(), recording, map, end)
        })
    }

    fn sum_up(path: PathBuf, recording: Arc<Recording>, map: MapId, end: UnixTime) -> Self {
        let begin = recording.begin();
        let end = end.moment(begin);
        let last = recording.last();
        Opened {
            present: present(&recording, map),
            diary: Diary::read(&recording, map),
            outfits: Outfits::default(),
            motions: Arc::default(),
            online: online(&recording, map, end),
            names: recording.names().iter().map(|name| shown(name)).collect(),
            last: last.map_or(end, |last| last.time().moment(begin)),
            path,
            recording,
            map,
            begin,
            end,
            live: None,
        }
    }

    /// Returns the moment to show while the view keeps up with the running game.
    pub(crate) fn edge(&self) -> Duration {
        let captures = self.captures();
        let (last, _) = captures.capture(captures.len() - 1);
        let last = last.time().since(self.begin).max(self.end.since_begin());
        let now = unix_time().since(self.begin);
        now.saturating_sub(DELAY).min(last)
    }

    /// Returns the nearest moment that the diary knows.
    ///
    /// The running game is always a bit further.
    pub(crate) fn known(&self, moment: Duration) -> Moment {
        let moment = Moment::from(moment);
        match self.live {
            Some(_) if self.last == self.end => moment.min(self.last),
            _ => moment,
        }
    }

    /// Returns whether the player was already there when this was summed up.
    pub(crate) fn knows(&self, player: PlayerId) -> bool {
        player.index() < self.names.len()
    }

    /// Returns what a player wears at a moment, as [`Outfits`] has it.
    pub(crate) fn outfit(&self, player: PlayerId, moment: Duration) -> Arc<str> {
        self.outfits.at(player, self.begin + moment)
    }

    /// Returns what the animations of everyone follow, which the running game waits for.
    pub(crate) fn motions(&self) -> MutexGuard<'_, Motions> {
        self.motions.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Returns the time of a moment.
    pub(crate) fn time(&self, moment: Moment) -> UnixTime {
        self.begin + moment.since_begin()
    }

    /// Writes the time of a moment where this computer is.
    pub(crate) fn date(&self, moment: Moment, format: &str) -> String {
        date(self.time(moment), format)
    }

    /// Returns where a moment is from 0 for the beginning to 1 for the end.
    pub(crate) fn share(&self, moment: Moment) -> f32 {
        moment.as_millis() as f32 / self.end.as_millis().max(1) as f32
    }

    /// Returns the name of the map.
    pub(crate) fn map_name(&self) -> &str {
        let name = self.recording.maps().get(self.map.index());
        name.map_or("", String::as_str)
    }

    /// Returns the server of the running game.
    pub(crate) fn server(&self) -> Option<&Place> {
        self.live.as_ref()?.server.as_ref()
    }

    /// Returns all captures, up to this instant in the running game.
    pub(crate) fn captures(&self) -> AllCaptures<'_> {
        let recent = self.live.as_ref().map(|live| live.recent.as_ref());
        AllCaptures::new(&self.recording, self.time(self.last), recent)
    }

    /// Returns the fewest and the most people in the graph.
    pub(crate) fn span(&self) -> (f32, f32) {
        let online = self.online.iter().copied();
        (
            online.clone().reduce(f32::min).unwrap_or(0.0),
            online.fold(0.0, f32::max),
        )
    }

    /// Returns a player's name, which is missing when the recording was cut off.
    pub(crate) fn name(&self, player: PlayerId) -> &str {
        let name = self.names.get(player.index());
        name.map_or_else(|| readable(""), String::as_str)
    }

    /// Returns a player's name with a note for the one who recorded.
    pub(crate) fn full_name(&self, player: PlayerId) -> String {
        let name = self.name(player);
        match player {
            PlayerId::YOU => format!("{name} (you)"),
            _ => name.to_owned(),
        }
    }
}

/// Returns a name as it is shown and searched.
fn shown(name: &str) -> String {
    let name = readable(name.strip_prefix(PREFIX).unwrap_or(name));
    // Few fonts have fancy letters, and nobody can type them to search.
    let plain = ComposingNormalizerBorrowed::new_nfkc().normalize(name);
    plain.into_owned()
}

#[cfg(test)]
mod tests {
    use lycan_recording::samples::recording;

    use super::*;

    #[test]
    fn a_name_is_shown_in_letters_that_can_be_typed() {
        assert_eq!(shown("Player - \u{1d4ea}\u{1d500}\u{1d4ea}"), "awa");
        assert_eq!(shown("Player - \u{82b1}"), "\u{82b1}");
        assert_eq!(shown("Anna"), "Anna");
    }

    #[test]
    fn a_recording_without_anyone_is_an_error() {
        let recording = Arc::new(recording(&[]));
        let opened = Opened::new(PathBuf::new(), recording, MapId::default());
        assert_eq!(opened.unwrap_err().to_string(), "nobody was recorded yet");
    }
}
