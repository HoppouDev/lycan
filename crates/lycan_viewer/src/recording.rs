//! Opens recordings, and sums up who was there when.

use std::cmp::Reverse;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, MutexGuard, PoisonError};
use std::time::Duration;

use bevy::prelude::*;
use icu_normalizer::ComposingNormalizerBorrowed;
use lycan::clock::unix_time;
use lycan_recording::format::{Capture, Entry, MAPS, RECORDINGS};
use lycan_recording::steps::{GAP, parts, steps};
use lycan_recording::{Captures, MapId, Moment, PlayerId, Recording, UnixTime, folder};
use rayon::prelude::*;
use thiserror::Error;

use crate::diary::Diary;
use crate::live::{DELAY, Live, Place};
use crate::text::date;
use crate::words::readable;

/// Starts the name of everyone in Mouse Fishing, where it says nothing.
const PREFIX: &str = "Player - ";
/// Is how many values the graph of people online has.
pub(crate) const GRAPH: usize = 160;

/// Tells why a recording can't be shown.
#[derive(Debug, Error)]
pub(crate) enum Error {
    #[error(transparent)]
    Read(#[from] lycan_recording::Error),
    #[error("nobody was recorded yet")]
    Nobody,
}

/// Tells why a recording can't be thrown away.
#[derive(Debug, Error)]
pub(crate) enum ThrowError {
    #[error(transparent)]
    Look(#[from] io::Error),
    #[error("it is still running, so stop it first")]
    Running,
    #[error("{}: {source}", path.display())]
    File { path: PathBuf, source: io::Error },
    #[error(transparent)]
    Trash(trash::Error),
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
    pub(crate) folder: PathBuf,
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
    /// Has how many people were online in the middle of each part of the time.
    pub(crate) online: Vec<f32>,
    /// Is missing for a recording from the disk.
    pub(crate) live: Option<Live>,
}

impl Opened {
    /// Opens a recording from the disk.
    pub(crate) fn open(folder: PathBuf, map: MapChoice) -> Result<Self, Error> {
        let recording = Recording::open(&folder)?;
        let map = match map {
            MapChoice::Longest => main_map(&recording),
            MapChoice::One(map) => map,
        };
        Opened::new(folder, Arc::new(recording), map)
    }

    /// Sums up a map of a recording.
    pub(crate) fn new(
        folder: PathBuf,
        recording: Arc<Recording>,
        map: MapId,
    ) -> Result<Self, Error> {
        let last = recording.last().ok_or(Error::Nobody)?.time();
        Ok(Opened::sum_up(folder, recording, map, last))
    }

    /// Sums up what happened in the running game so far.
    pub(crate) fn follow(recording: Arc<Recording>, map: MapId, live: Live) -> Result<Self, Error> {
        let last = recording.last().ok_or(Error::Nobody)?.time();
        // In the running game, time goes on when nobody is there.
        let end = last.max(live.time);
        Ok(Opened {
            live: Some(live),
            ..Opened::sum_up(PathBuf::new(), recording, map, end)
        })
    }

    fn sum_up(folder: PathBuf, recording: Arc<Recording>, map: MapId, end: UnixTime) -> Self {
        let begin = recording.begin();
        let end = end.moment(begin);
        let last = recording.last();
        Opened {
            present: present(&recording, map),
            diary: Diary::read(&recording, map),
            online: online(&recording, map, end),
            names: recording.names().iter().map(|name| shown(name)).collect(),
            last: last.map_or(end, |last| last.time().moment(begin)),
            folder,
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

    /// Returns the server of the running game, if others can join it.
    pub(crate) fn server(&self) -> Option<&Place> {
        self.live.as_ref()?.server.as_ref()
    }

    /// Returns all captures, up to this instant in the running game.
    pub(crate) fn captures(&self) -> AllCaptures<'_> {
        let live = self.live.as_ref();
        let recent = live.map(|live| {
            let recent = live.recent.lock();
            recent.unwrap_or_else(PoisonError::into_inner)
        });
        let last = self.time(self.last);
        let known = recent.as_ref().map_or(0, |recent| {
            let times = (0..recent.len()).map(|index| recent.get(index).0.time());
            times.take_while(|time| *time <= last).count()
        });
        AllCaptures {
            recording: &self.recording,
            recent,
            known,
        }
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

/// Has the captures of a recording, and then those that came after it in the running game.
#[derive(Debug)]
pub(crate) struct AllCaptures<'a> {
    recording: &'a Recording,
    recent: Option<MutexGuard<'a, Captures>>,
    /// Counts the recent captures that the recording has as well.
    known: usize,
}

impl AllCaptures<'_> {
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

/// Is a map of a recording that can be opened.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Offer {
    pub(crate) folder: PathBuf,
    pub(crate) map: MapChoice,
    /// Is set when the recording has other maps as well.
    pub(crate) is_part: bool,
    pub(crate) map_name: String,
    /// Are when the first and the last capture were taken.
    pub(crate) times: [UnixTime; 2],
}

/// Returns every recording with something in it, the newest first.
pub(crate) fn offers() -> Vec<Offer> {
    let maps = |folder: PathBuf| {
        // A recording without any capture has nothing to show.
        let times = folder::times(&folder).ok()?;
        let names = std::fs::read_to_string(folder.join(MAPS)).unwrap_or_default();
        let has_several = names.lines().count() > 1;
        let offer = move |(map, name): (u32, &str)| Offer {
            folder: folder.clone(),
            map: MapChoice::One(map.into()),
            is_part: has_several,
            map_name: name.to_owned(),
            times,
        };
        Some((0..).zip(names.lines()).map(offer).collect::<Vec<_>>())
    };
    let folders = folder::all(Path::new(RECORDINGS)).into_iter();
    folders.filter_map(maps).flatten().collect()
}

/// Moves a whole recording to the trash of the desktop, from which it can come back.
pub(crate) fn throw_away(folder: &Path) -> Result<(), ThrowError> {
    if folder::is_running(folder)? {
        return Err(ThrowError::Running);
    }
    trash::delete(folder).map_err(|e| match e {
        // The error itself only shows its fields.
        trash::Error::FileSystem { path, source } => ThrowError::File { path, source },
        e => ThrowError::Trash(e),
    })
}

/// Returns a name as it is shown and searched.
fn shown(name: &str) -> String {
    let name = readable(name.strip_prefix(PREFIX).unwrap_or(name));
    // Few fonts have fancy letters, and nobody can type them to search.
    let plain = ComposingNormalizerBorrowed::new_nfkc().normalize(name);
    plain.into_owned()
}

/// Returns the map with the most captures.
pub(crate) fn main_map(recording: &Recording) -> MapId {
    let mut captures = vec![0; recording.maps().len()];
    for index in 0..recording.len() {
        if let Some(count) = captures.get_mut(recording.capture(index).0.map().index()) {
            *count += 1;
        }
    }
    let most = (0..).zip(captures).max_by_key(|(_, count)| *count);
    most.and_then(|(map, _)| MapId::new(map))
        .unwrap_or_default()
}

/// Returns everyone who was on a map with their time, the longest first.
fn present(recording: &Recording, map: MapId) -> Vec<(PlayerId, Duration)> {
    let count = recording.names().len();
    let times = parts(recording).into_par_iter().map(|part| {
        let mut times = vec![Duration::ZERO; count];
        steps(recording, map, part, |step| {
            times[step.player.index()] += step.length;
        });
        times
    });
    let add = |mut all: Vec<Duration>, times: Vec<Duration>| {
        all.iter_mut()
            .zip(times)
            .for_each(|(all, time)| *all += time);
        all
    };
    let times = times.reduce(|| vec![Duration::ZERO; count], add);
    let mut present: Vec<_> = recording.players().zip(times).collect();
    present.retain(|(_, time)| !time.is_zero());
    present.sort_by_key(|(_, time)| Reverse(*time));
    present
}

/// Returns how many people were on a map at a time, and nobody in a gap.
pub(crate) fn count(recording: &Recording, map: MapId, time: UnixTime) -> u32 {
    let (capture, _) = recording.capture(recording.find(time));
    let is_near = capture.map() == map && time.since(capture.time()) <= GAP;
    if is_near { capture.players() } else { 0 }
}

/// Returns how many people were on a map in the middle of each part of the time.
fn online(recording: &Recording, map: MapId, end: Moment) -> Vec<f32> {
    let halves = 2 * GRAPH as u32;
    let middles = (0..GRAPH as u32).map(|part| end.since_begin() * (2 * part + 1) / halves);
    middles
        .map(|middle| count(recording, map, recording.begin() + middle) as f32)
        .collect()
}

#[cfg(test)]
mod tests {
    use lycan_recording::format::CAPTURES;

    use lycan_recording::samples::recording;

    use super::*;

    #[test]
    fn a_name_is_shown_in_letters_that_can_be_typed() {
        assert_eq!(shown("Player - \u{1d4ea}\u{1d500}\u{1d4ea}"), "awa");
        assert_eq!(shown("Player - \u{82b1}"), "\u{82b1}");
        assert_eq!(shown("Anna"), "Anna");
    }

    #[test]
    fn a_running_recording_is_not_thrown_away() {
        let folder = std::env::temp_dir().join(format!("lycan-throw-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let captures = std::fs::File::create(folder.join(CAPTURES)).unwrap();
        captures.lock().unwrap();
        let why = throw_away(&folder).unwrap_err();
        assert!(folder.exists());
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(why.to_string(), "it is still running, so stop it first");
    }

    #[test]
    fn the_main_map_has_the_most_captures_and_others_leave_a_gap() {
        let (one, two) = ([(3, Vec3::ZERO)], [(3, Vec3::ZERO), (4, Vec3::ONE)]);
        let captures: Vec<_> = (0..300)
            .map(|i| match i {
                0..100 => (i * 100, 0, &one[..]),
                _ => (i * 100, 1, &two[..]),
            })
            .collect();
        let recording = Arc::new(recording(&captures));
        let opened = Opened::new(PathBuf::new(), recording, 1.into()).unwrap();
        assert_eq!(main_map(&opened.recording), 1.into());
        assert_eq!(opened.begin, UnixTime::default());
        assert_eq!(opened.end, Moment::from_millis(29_900));
        assert_eq!((opened.online[10], opened.online[GRAPH - 1]), (0.0, 2.0));
        let counts = [5_000, 10_000, 30_900, 31_000];
        let counts = counts.map(UnixTime::from_millis);
        let counts = counts.map(|time| count(&opened.recording, 1.into(), time));
        assert_eq!(counts, [0, 2, 2, 0]);
        let times = opened.present.iter().map(|(_, time)| time.as_millis());
        assert_eq!(times.collect::<Vec<_>>(), [19_900, 19_900]);
        assert_eq!(opened.name(3.into()), "Player 3");
        assert_eq!(opened.name(999.into()), "(no visible name)");
    }

    #[test]
    fn a_recording_without_anyone_is_an_error() {
        let recording = Arc::new(recording(&[]));
        let opened = Opened::new(PathBuf::new(), recording, MapId::default());
        assert_eq!(opened.unwrap_err().to_string(), "nobody was recorded yet");
    }
}
