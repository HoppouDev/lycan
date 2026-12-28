//! Writes where players and things are into the files of a recording.
//!
//! [`lycan_recording::format`] describes them.

use std::io::{self, Write};

use lycan_recording::format::{CAPTURES, CHANGES, Entry, MAPS, NAMES, TEXTS, THING_NAMES, THINGS};
use lycan_recording::{Captures, PlayerId, UnixTime};

use super::log::Log;
use crate::facts::Facts;
use crate::ids::{self, Ids, Names};
use crate::players::Sample;

/// Writes captures, the names that their ids stand for, what else changed, and where things are.
#[derive(Debug)]
pub(crate) struct Tape<W> {
    started: UnixTime,
    captures: W,
    ids: Ids<W>,
    log: Log<W>,
    things: W,
    thing_names: Names<W>,
    /// Keeps its memory from one capture to the next.
    buffer: Captures,
    /// Counts the bytes of all files but those with names and texts.
    size: u64,
}

impl<W: Write> Tape<W> {
    /// Starts a recording, for which `create` creates the file with each name.
    pub(crate) fn new(
        started: UnixTime,
        create: impl Fn(&str) -> io::Result<W>,
    ) -> io::Result<Self> {
        Ok(Tape {
            started,
            captures: create(CAPTURES)?,
            ids: Ids::new(create(NAMES)?, create(MAPS)?),
            log: Log::new(create(CHANGES)?, create(TEXTS)?),
            things: create(THINGS)?,
            thing_names: Names::new(create(THING_NAMES)?),
            buffer: Captures::default(),
            size: 0,
        })
    }

    /// Writes a capture of all players with what else was found, and nothing when there are none.
    pub(crate) fn add(
        &mut self,
        time: UnixTime,
        samples: &[Sample],
        facts: &Facts,
    ) -> Result<(), ids::Error> {
        if samples.is_empty() {
            return Ok(());
        }
        self.buffer.clear();
        self.ids.capture(time, samples, &mut self.buffer)?;
        // A single write keeps the capture whole when the program is stopped.
        self.captures.write_all(self.buffer.as_bytes())?;
        let (capture, entries) = self.buffer.get(0);
        let changes = self.log.add(capture, entries, &facts.list)?;
        self.size += (self.buffer.as_bytes().len() + changes) as u64;

        let mut things = Vec::new();
        for thing in &facts.things {
            // A recording can go on without the things that no id is left for.
            if let Some(id) = PlayerId::new(self.thing_names.id(&thing.name)?) {
                things.push(Entry::new(id, thing.position, thing.yaw));
            }
        }
        if !things.is_empty() {
            let map = capture.map();
            self.buffer.clear();
            self.buffer.push(time, map, things);
            self.things.write_all(self.buffer.as_bytes())?;
            self.size += self.buffer.as_bytes().len() as u64;
        }
        Ok(())
    }

    /// Describes how the recording is going.
    pub(crate) fn status(&self, time: UnixTime, players: usize) -> String {
        let seconds = time.since(self.started).as_secs();
        format!(
            "{}:{:02}:{:02}  {players} players, {} seen, {:.1} MB",
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60,
            self.ids.names().len(),
            self.size as f64 / 1e6,
        )
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use glam::Vec3;

    use super::*;
    use crate::facts::Thing;
    use crate::players::tests::sample;

    /// Is the size of a slot that programs which read recordings rely on.
    const SLOT: usize = 20;

    fn tape() -> Tape<Vec<u8>> {
        Tape::new(UnixTime::default(), |_| Ok(Vec::new())).unwrap()
    }

    /// Returns the number at a place in a slot, as another program would read it.
    fn int(bytes: &[u8], slot: usize, at: usize) -> i32 {
        let at = slot * SLOT + at;
        i32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
    }

    #[test]
    fn a_capture_has_the_documented_bytes() {
        let mut tape = tape();
        let time = UnixTime::from_millis(1_798_227_518_123);
        let samples = [sample("me", "pond"), sample("you", "pond")];
        tape.add(time, &samples, &Facts::default()).unwrap();

        let bytes = tape.captures.as_slice();
        assert_eq!(bytes.len(), 3 * SLOT);
        assert_eq!(int(bytes, 0, 0), -1);
        let unix_ms = u64::from_le_bytes(bytes[4..12].try_into().unwrap());
        assert_eq!(unix_ms, 1_798_227_518_123);
        assert_eq!((int(bytes, 0, 12), int(bytes, 0, 16)), (2, 0));

        assert_eq!((int(bytes, 1, 0), int(bytes, 2, 0)), (0, 1));
        let floats = [4, 8, 12, 16].map(|at| f32::from_bits(int(bytes, 2, at) as u32));
        assert_eq!(floats, [1.0, 2.0, 3.0, -90.0]);
    }

    #[test]
    fn captures_follow_each_other_without_a_gap() {
        let mut tape = tape();
        for names in [&["me", "you"][..], &[], &["me"], &["me", "new", "you"]] {
            let samples: Vec<Sample> = names.iter().map(|name| sample(name, "pond")).collect();
            tape.add(UnixTime::default(), &samples, &Facts::default())
                .unwrap();
        }
        let slots = 0..tape.captures.len() / SLOT;
        let ids: Vec<i32> = slots.map(|slot| int(&tape.captures, slot, 0)).collect();
        assert_eq!(ids, [-1, 0, 1, -1, 0, -1, 0, 2, 1]);
    }

    #[test]
    fn things_are_written_like_players_when_there_are_some() {
        let mut tape = tape();
        let thing = |name: &str, x| Thing {
            name: name.to_owned(),
            position: Vec3::new(x, 2.0, 3.0),
            yaw: 90.0,
        };
        let [shell, duck] = ["shell_1 8c9b7e41", "duck 3f2a91c0"];
        for things in [
            vec![],
            vec![thing(shell, 1.0), thing(duck, 4.0)],
            vec![thing(duck, 5.0)],
        ] {
            let facts = Facts {
                things,
                ..Facts::default()
            };
            let samples = [sample("me", "pond")];
            tape.add(UnixTime::from_millis(7), &samples, &facts)
                .unwrap();
        }
        let bytes = tape.things.as_slice();
        assert_eq!(bytes.len(), 5 * SLOT);
        let ids = [0, 1, 2, 3, 4].map(|slot| int(bytes, slot, 0));
        assert_eq!(ids, [-1, 0, 1, -1, 1]);
        let numbers = [4, 12, 16].map(|at| int(bytes, 3, at));
        assert_eq!(numbers, [7, 1, 0]);
        let floats = [4, 8, 12, 16].map(|at| f32::from_bits(int(bytes, 4, at) as u32));
        assert_eq!(floats, [5.0, 2.0, 3.0, 90.0]);
        let names = tape.thing_names.file();
        assert_eq!(names, b"shell_1 8c9b7e41\nduck 3f2a91c0\n");
    }

    #[test]
    fn the_status_counts_hours_and_everyone_seen() {
        let mut tape = tape();
        let samples = [sample("me", "pond"), sample("you", "pond")];
        tape.add(UnixTime::default(), &samples, &Facts::default())
            .unwrap();
        let time = UnixTime::from(Duration::from_secs(8 * 3600 + 62));
        assert_eq!(tape.status(time, 1), "8:01:02  1 players, 2 seen, 0.0 MB");
    }
}
