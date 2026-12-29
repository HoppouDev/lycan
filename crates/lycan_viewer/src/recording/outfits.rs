//! Knows what everyone wore when.

use std::path::Path;
use std::sync::Arc;

use bevy::platform::collections::HashMap;
use lycan_recording::change::{Changes, Channel};
use lycan_recording::{Error, PlayerId, UnixTime};

/// Has what everyone wore, in the texts of [`Channel::Outfit`].
#[derive(Clone, Debug, Default)]
pub(crate) struct Outfits {
    /// Has each outfit of a player with the time since when they wore it, the first one first.
    worn: HashMap<PlayerId, Vec<(UnixTime, Arc<str>)>>,
}

impl Outfits {
    /// Reads the outfits of the recording in a folder, of which older recordings have none.
    pub(super) fn open(folder: &Path) -> Result<Self, Error> {
        let changes = Changes::open(folder)?;
        let mut outfits = Outfits::default();
        for index in 0..changes.len() {
            let (capture, changed) = changes.get(index);
            for change in changed {
                let line = change.value()[0] as usize;
                if change.channel() == Some(Channel::Outfit)
                    && let (Some(player), Some(outfit)) =
                        (change.player(), changes.texts().get(line))
                {
                    outfits.add(player, capture.time(), outfit);
                }
            }
        }
        Ok(outfits)
    }

    /// Adds what someone wears from a time on, which must not be earlier than the last one.
    pub(crate) fn add(&mut self, player: PlayerId, time: UnixTime, outfit: &str) {
        let worn = self.worn.entry(player).or_default();
        if worn.last().is_none_or(|(_, last)| **last != *outfit) {
            worn.push((time, outfit.into()));
        }
    }

    /// Returns what someone wore at a time, which is nothing when nobody knows.
    pub(super) fn at(&self, player: PlayerId, time: UnixTime) -> Arc<str> {
        let Some(worn) = self.worn.get(&player) else {
            return Arc::default();
        };
        // They are read a bit after someone joined, who most likely already wore the first one.
        let next = worn.partition_point(|(since, _)| *since <= time);
        Arc::clone(&worn[next.saturating_sub(1)].1)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use lycan_recording::change::Change;
    use lycan_recording::format::{CHANGES, Entry, TEXTS};
    use lycan_recording::{Captures, MapId};

    use super::*;

    #[test]
    fn people_wear_what_they_last_changed_to() {
        let folder = std::env::temp_dir().join(format!("lycan-outfits-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let unknown = Outfits::open(&folder).unwrap();

        let change = |channel, line| Change::new(Some(1.into()), channel, [line, 0, 0]);
        let ping = change(Channel::Ping, 2);
        let mut written = Captures::default();
        for (time, changes) in [
            (1000, &[ping][..]),
            (2000, &[change(Channel::Outfit, 0), ping]),
            (3000, &[ping, change(Channel::Outfit, 2)]),
        ] {
            let slots = changes.iter().map(|change| Entry::from(*change));
            written.push(UnixTime::from_millis(time), MapId::default(), slots);
        }
        fs::write(folder.join(CHANGES), written.as_bytes()).unwrap();
        fs::write(folder.join(TEXTS), "top=sleeve\npond\ntop=dress\n").unwrap();
        let outfits = Outfits::open(&folder).unwrap();
        fs::remove_dir_all(&folder).unwrap();

        for (time, outfit) in [
            (0, "top=sleeve"),
            (2000, "top=sleeve"),
            (2999, "top=sleeve"),
            (3000, "top=dress"),
            (9000, "top=dress"),
        ] {
            let worn = outfits.at(1.into(), UnixTime::from_millis(time));
            assert_eq!(*worn, *outfit, "at {time}");
        }
        assert_eq!(*outfits.at(2.into(), UnixTime::MAX), *"");
        assert_eq!(*unknown.at(1.into(), UnixTime::MAX), *"");
    }
}
