//! Reads earlier recordings of the map that is played.

use std::io::Sink;
use std::path::{Path, PathBuf};
use std::time::Duration;

use lycan::ids::Ids;
use lycan_recording::format::{CAPTURES, RECORDINGS};
use lycan_recording::{Captures, MapId, PlayerId, Recording, UnixTime, folder};

/// Is how many bytes of earlier recordings are read, which is about three long ones.
const MOST: u64 = 2_000_000_000;
/// Is the time between two of their captures that count, to save memory.
const STEP: Duration = Duration::from_millis(500);

/// Returns what happened in earlier recordings of a map, and gives ids to everyone in them.
pub(super) fn read_older(map: &str, ids: &mut Ids<Sink>) -> Captures {
    let mut older = Captures::default();
    for folder in affordable(folder::all(Path::new(RECORDINGS))) {
        // A recording that can't be read only leaves the map emptier.
        if let Ok(recording) = Recording::open(&folder) {
            add_older(&recording, map, ids, &mut older);
        }
    }
    older
}

/// Returns as many of the newest recordings as can be read quickly, the oldest first.
fn affordable(newest_first: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut left = MOST;
    let fits = |folder: &PathBuf| {
        let captures = folder.join(CAPTURES).metadata();
        let rest = left.checked_sub(captures.map_or(0, |captures| captures.len()));
        left = rest.unwrap_or(left);
        rest.is_some()
    };
    let mut folders: Vec<PathBuf> = newest_first.into_iter().take_while(fits).collect();
    folders.reverse();
    folders
}

/// Adds the captures of a map, with other ids for its players.
fn add_older(recording: &Recording, map: &str, ids: &mut Ids<Sink>, older: &mut Captures) {
    let Some(map) = recording.map(map) else {
        return;
    };
    let names = recording.names().iter();
    let players: Vec<Option<PlayerId>> = names.map(|name| ids.player(name).ok()).collect();
    let mut last = UnixTime::default();
    for index in 0..recording.len() {
        let (capture, entries) = recording.capture(index);
        if capture.map() != map || capture.time().since(last) < STEP {
            continue;
        }
        last = capture.time();
        // A recording that was cut off can miss a name, and then there are fewer.
        let entries = entries.iter().filter_map(|entry| {
            let player = *players.get(entry.player()?.index())?;
            Some(entry.with_player(player?))
        });
        older.push(last, MapId::default(), entries);
    }
}

#[cfg(test)]
mod tests {
    use bevy::math::Vec3;
    use lycan_recording::format::Entry;
    use lycan_recording::samples::recording;

    use super::*;

    #[test]
    fn earlier_captures_get_other_ids_and_only_count_on_the_same_map() {
        let here = [(0, Vec3::ZERO), (4, Vec3::ONE)];
        let earlier = recording(&[
            (1000, 0, &here),
            (1100, 0, &here),
            (1500, 0, &here),
            (2000, 1, &here),
        ]);
        let mut ids = Ids::default();
        ids.player("You").unwrap();
        let mut older = Captures::default();
        add_older(&earlier, &earlier.maps()[0], &mut ids, &mut older);
        let times = (0..older.len()).map(|index| older.get(index).0.time().as_millis());
        assert_eq!(times.collect::<Vec<_>>(), [1000, 1500]);
        let players = older.get(0).1.iter().filter_map(Entry::player);
        // One name was known before, and all names of the recording came after it.
        assert_eq!(players.collect::<Vec<_>>(), [1, 5].map(PlayerId::from));
        add_older(&earlier, "elsewhere", &mut ids, &mut older);
        assert_eq!(older.len(), 2);
    }
}
