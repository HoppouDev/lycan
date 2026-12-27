//! Opens recordings, and sums up who was there when.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, MutexGuard, PoisonError};

use crate::words::readable;
use bevy::prelude::*;
use icu_normalizer::ComposingNormalizerBorrowed;
use lycan::clock::unix_time;
use lycan_recording::Recording;
use lycan_recording::format::{Capture, Entry, MAPS, RECORDINGS};
use rayon::prelude::*;

use crate::diary::Diary;
use crate::live::{DELAY, Live};
use crate::steps::{GAP, parts, steps};

/// Starts the name of everyone in Mouse Fishing, where it says nothing.
const PREFIX: &str = "Player - ";
/// Is how many values the graph of people online has.
pub(crate) const GRAPH: usize = 160;

/// Is the recording that is shown, or the running game.
#[derive(Debug, Resource)]
pub(crate) struct Opened {
    /// Is empty for the running game.
    pub(crate) folder: PathBuf,
    pub(crate) recording: Arc<Recording>,
    /// Is the map that is shown, because maps share the same places.
    pub(crate) map: u32,
    /// Is the unix time of the first capture in milliseconds.
    pub(crate) begin: u64,
    /// Is the time from the first to the last capture in milliseconds.
    pub(crate) length: u32,
    /// Is the moment of the last capture, which is earlier than the end when nobody is there.
    last: u32,
    /// Has everyone's name, or a note when nobody can see any of it.
    names: Vec<String>,
    /// Has the time that each player was on the map in milliseconds, with their id.
    pub(crate) present: Vec<(u16, f32)>,
    /// Knows who was there when.
    pub(crate) diary: Diary,
    /// Has how many people were online in the middle of each part of the time.
    pub(crate) online: Vec<f32>,
    /// Is missing for a recording from the disk.
    pub(crate) live: Option<Live>,
}

impl Opened {
    /// Opens a map of a recording, or the one with the most time.
    pub(crate) fn open(folder: PathBuf, map: Option<u32>) -> io::Result<Self> {
        let recording = Recording::open(&folder)?;
        let map = map.unwrap_or_else(|| main_map(&recording));
        Opened::new(folder, Arc::new(recording), map, None)
    }

    /// Sums up a map of a recording.
    pub(crate) fn new(
        folder: PathBuf,
        recording: Arc<Recording>,
        map: u32,
        live: Option<Live>,
    ) -> io::Result<Self> {
        let Some(last) = recording.len().checked_sub(1) else {
            return Err(io::Error::other("nobody was recorded yet"));
        };
        let [begin, end] = [0, last].map(|index| recording.capture(index).0.unix_ms);
        // In the running game, time goes on when nobody is there.
        let end = live.as_ref().map_or(end, |live| end.max(live.time));
        let last = recording.capture(last).0.unix_ms;
        let [last, length] = [last, end].map(|time| time.saturating_sub(begin) as u32);
        Ok(Opened {
            present: present(&recording, map),
            diary: Diary::read(&recording, map),
            online: online(&recording, map, length),
            names: recording.names().iter().map(|name| shown(name)).collect(),
            folder,
            recording,
            map,
            begin,
            length,
            last,
            live,
        })
    }

    /// Returns the moment to show while the view keeps up with the running game.
    pub(crate) fn edge(&self) -> f64 {
        let since = unix_time().as_millis() as f64 - self.begin as f64;
        let captures = self.captures();
        let last = captures.capture(captures.len() - 1).0.unix_ms;
        let last = last.saturating_sub(self.begin) as f64;
        (since - DELAY).clamp(0.0, last.max(self.length.into()))
    }

    /// Returns the nearest moment that the diary knows.
    ///
    /// The running game is always a bit further.
    pub(crate) fn known(&self, moment: f64) -> u32 {
        let moment = moment as u32;
        match self.live {
            Some(_) if self.last == self.length => moment.min(self.last),
            _ => moment,
        }
    }

    /// Returns whether the player was already there when this was summed up.
    pub(crate) fn knows(&self, player: u16) -> bool {
        usize::from(player) < self.names.len()
    }

    /// Returns all captures, up to this instant in the running game.
    pub(crate) fn captures(&self) -> Captures<'_> {
        let live = self.live.as_ref();
        let recent = live.map(|live| {
            let recent = live.recent.lock();
            recent.unwrap_or_else(PoisonError::into_inner)
        });
        let last = self.begin + u64::from(self.last);
        let known = recent.as_ref().map_or(0, |recent| {
            let times = (0..recent.len()).map(|index| recent.capture(index).0.unix_ms);
            times.take_while(|time| *time <= last).count()
        });
        Captures {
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
    pub(crate) fn name(&self, player: u16) -> &str {
        let name = self.names.get(usize::from(player));
        name.map_or_else(|| readable(""), String::as_str)
    }
}

/// Has the captures of a recording, and then those that came after it in the running game.
#[derive(Debug)]
pub(crate) struct Captures<'a> {
    recording: &'a Recording,
    recent: Option<MutexGuard<'a, Recording>>,
    /// Counts the recent captures that the recording has as well.
    known: usize,
}

impl Captures<'_> {
    pub(crate) fn len(&self) -> usize {
        let recent = self.recent.as_ref().map_or(0, |recent| recent.len());
        self.recording.len() + recent - self.known
    }

    pub(crate) fn capture(&self, index: usize) -> (&Capture, &[Entry]) {
        match (index.checked_sub(self.recording.len()), &self.recent) {
            (Some(index), Some(recent)) => recent.capture(index + self.known),
            _ => self.recording.capture(index),
        }
    }

    /// Returns the last capture at or before a unix time in milliseconds, or the first one.
    pub(crate) fn find(&self, unix_ms: u64) -> usize {
        match &self.recent {
            Some(recent)
                if self.known < recent.len() && recent.capture(self.known).0.unix_ms <= unix_ms =>
            {
                self.recording.len() + recent.find(unix_ms) - self.known
            }
            _ => self.recording.find(unix_ms),
        }
    }
}

/// Is a map of a recording that can be opened.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Offer {
    pub(crate) folder: PathBuf,
    /// Is missing when the recording has only one map.
    pub(crate) map: Option<u32>,
    pub(crate) map_name: String,
    /// Is the unix time of the first and the last capture in milliseconds.
    pub(crate) times: [u64; 2],
}

/// Returns every recording with something in it, the newest first.
pub(crate) fn offers() -> Vec<Offer> {
    let maps = |folder: PathBuf| {
        // A recording without any capture has nothing to show.
        let times = lycan_recording::times(&folder).ok()?;
        let names = std::fs::read_to_string(folder.join(MAPS)).unwrap_or_default();
        let has_several = names.lines().count() > 1;
        let offer = move |(map, name): (u32, &str)| Offer {
            folder: folder.clone(),
            map: has_several.then_some(map),
            map_name: name.to_owned(),
            times,
        };
        Some((0..).zip(names.lines()).map(offer).collect::<Vec<_>>())
    };
    let folders = lycan_recording::folders(Path::new(RECORDINGS)).into_iter();
    folders.filter_map(maps).flatten().collect()
}

/// Moves a whole recording to the trash of the desktop, from which it can come back.
pub(crate) fn throw_away(folder: &Path) -> io::Result<()> {
    if lycan_recording::is_running(folder)? {
        return Err(io::Error::other("it is still running, so stop it first"));
    }
    trash::delete(folder).map_err(|e| match e {
        // The error itself only shows its fields.
        trash::Error::FileSystem { path, source } => {
            io::Error::other(format!("{}: {source}", path.display()))
        }
        e => io::Error::other(e),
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
pub(crate) fn main_map(recording: &Recording) -> u32 {
    let mut captures = vec![0; recording.maps().len()];
    for index in 0..recording.len() {
        if let Some(count) = captures.get_mut(recording.capture(index).0.map as usize) {
            *count += 1;
        }
    }
    let most = (0..).zip(captures).max_by_key(|(_, count)| *count);
    most.map_or(0, |(map, _)| map)
}

/// Returns everyone who was on a map with their time, the longest first.
fn present(recording: &Recording, map: u32) -> Vec<(u16, f32)> {
    let count = recording.names().len();
    let times = parts(recording).into_par_iter().map(|part| {
        let mut times = vec![0.0; count];
        steps(recording, map, part, |step| {
            times[usize::from(step.player)] += step.length;
        });
        times
    });
    let add = |mut all: Vec<f32>, times: Vec<f32>| {
        all.iter_mut()
            .zip(times)
            .for_each(|(all, time)| *all += time);
        all
    };
    let times = times.reduce(|| vec![0.0; count], add);
    let mut present: Vec<(u16, f32)> = (0..).zip(times).filter(|(_, time)| *time > 0.0).collect();
    present.sort_by(|(_, a), (_, b)| b.total_cmp(a));
    present
}

/// Returns how many people were on a map at a unix time in milliseconds, and nobody in a gap.
pub(crate) fn count(recording: &Recording, map: u32, time: u64) -> u32 {
    let (capture, _) = recording.capture(recording.find(time));
    let is_near = capture.map == map && time.saturating_sub(capture.unix_ms) <= GAP;
    if is_near { capture.players } else { 0 }
}

/// Returns how many people were on a map in the middle of each part of the time.
fn online(recording: &Recording, map: u32, length: u32) -> Vec<f32> {
    let begin = recording.capture(0).0.unix_ms;
    let players = |part: usize| {
        let time = begin + (part as u64 * 2 + 1) * u64::from(length) / (2 * GRAPH as u64);
        count(recording, map, time) as f32
    };
    (0..GRAPH).map(players).collect()
}

#[cfg(test)]
mod tests {
    use lycan_recording::format::CAPTURES;

    use super::*;
    use crate::steps::tests::recording;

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
        let opened = Opened::new(PathBuf::new(), recording, 1, None).unwrap();
        assert_eq!(main_map(&opened.recording), 1);
        assert_eq!((opened.begin, opened.length), (0, 29_900));
        assert_eq!((opened.online[10], opened.online[GRAPH - 1]), (0.0, 2.0));
        let counts = [5_000, 10_000, 30_900, 31_000];
        let counts = counts.map(|time| count(&opened.recording, 1, time));
        assert_eq!(counts, [0, 2, 2, 0]);
        let times: Vec<f32> = opened
            .present
            .iter()
            .map(|(_, time)| time / 1000.0)
            .collect();
        assert_eq!(times, [19.9, 19.9]);
        assert_eq!(opened.name(3), "Player 3");
        assert_eq!(opened.name(999), "(no visible name)");
    }

    #[test]
    fn a_recording_without_anyone_is_an_error() {
        let recording = Arc::new(recording(&[]));
        let opened = Opened::new(PathBuf::new(), recording, 0, None);
        assert_eq!(opened.unwrap_err().to_string(), "nobody was recorded yet");
    }
}
