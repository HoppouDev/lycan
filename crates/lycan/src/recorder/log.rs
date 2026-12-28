//! Writes what changes about players and the world into the files of a recording.

use std::collections::HashMap;
use std::io::Write;

use lycan_recording::change::{Change, Channel};
use lycan_recording::format::{Capture, Entry};
use lycan_recording::{Captures, MapId, PlayerId};

use crate::facts::{Fact, Word};
use crate::ids::{self, Names};

/// Writes only what is different from before, and the texts that this refers to.
#[derive(Debug)]
pub(super) struct Log<W> {
    changes: W,
    texts: Names<W>,
    /// Has what was written last, with nobody as the player for the world.
    known: HashMap<(Option<PlayerId>, Channel), [u32; 3]>,
    /// Is the map on which this was.
    map: Option<MapId>,
    /// Keeps its memory from one capture to the next.
    buffer: Captures,
}

impl<W: Write> Log<W> {
    pub(super) fn new(changes: W, texts: W) -> Self {
        Log {
            changes,
            texts: Names::new(texts),
            known: HashMap::new(),
            map: None,
            buffer: Captures::default(),
        }
    }

    /// Writes what is new at a capture with these players, and returns how many bytes that takes.
    pub(super) fn add(
        &mut self,
        capture: &Capture,
        entries: &[Entry],
        facts: &[Fact],
    ) -> Result<usize, ids::Error> {
        let players: Vec<PlayerId> = entries.iter().filter_map(Entry::player).collect();
        if self.map != Some(capture.map()) {
            self.map = Some(capture.map());
            self.known.clear();
        }
        // Everything about somebody who returns is new again.
        self.known
            .retain(|(player, _), _| player.is_none_or(|player| players.contains(&player)));

        let mut changes = Vec::new();
        for fact in facts {
            let player = fact.player.map(|index| players[index]);
            let mut value = [0; 3];
            for (number, word) in value.iter_mut().zip(&fact.value) {
                *number = match word {
                    Word::Number(number) => *number,
                    Word::Text(text) => self.texts.id(text)? as u32,
                    Word::Player(index) => players[*index].index() as u32,
                };
            }
            let is_new = fact.channel.is_event()
                || self.known.insert((player, fact.channel), value) != Some(value);
            if is_new {
                changes.push(Change::new(player, fact.channel, value));
            }
        }
        if changes.is_empty() {
            return Ok(0);
        }
        self.buffer.clear();
        let slots = changes.into_iter().map(Entry::from);
        self.buffer.push(capture.time(), capture.map(), slots);
        // A single write keeps the changes whole when the program is stopped.
        self.changes.write_all(self.buffer.as_bytes())?;
        Ok(self.buffer.as_bytes().len())
    }
}

#[cfg(test)]
mod tests {
    use lycan_recording::UnixTime;

    use super::*;
    use crate::ids::Ids;
    use crate::players::tests::sample;

    /// Writes changes from looks at players, and returns the slots of each look as other programs see them.
    struct Looks {
        ids: Ids<std::io::Sink>,
        log: Log<Vec<u8>>,
    }

    impl Looks {
        fn new() -> Self {
            Looks {
                ids: Ids::default(),
                log: Log::new(Vec::new(), Vec::new()),
            }
        }

        /// Looks at players with these names, whose pings are given, on a server with a name.
        fn add(&mut self, scene: &str, pings: &[(&str, u32)], server: &str) -> Vec<[i32; 5]> {
            let samples: Vec<_> = pings.iter().map(|(name, _)| sample(name, scene)).collect();
            let mut now = Captures::default();
            let time = UnixTime::from_millis(7);
            self.ids.capture(time, &samples, &mut now).unwrap();
            let fact = |player, channel, word| Fact {
                player,
                channel,
                value: [word, Word::Number(0), Word::Number(0)],
            };
            let server = Word::Text(server.to_owned());
            let mut facts = vec![fact(None, Channel::ServerName, server)];
            let pings = pings.iter().enumerate();
            facts.extend(
                pings.map(|(player, (_, ping))| {
                    fact(Some(player), Channel::Ping, Word::Number(*ping))
                }),
            );
            let (capture, entries) = now.get(0);
            let size = self.log.add(capture, entries, &facts).unwrap();
            let bytes = std::mem::take(&mut self.log.changes);
            assert_eq!(bytes.len(), size);
            let numbers = bytes.as_chunks::<4>().0.iter().copied();
            let numbers: Vec<i32> = numbers.map(i32::from_le_bytes).collect();
            numbers.as_chunks().0.to_vec()
        }
    }

    #[test]
    fn only_what_is_new_gets_written() {
        let mut looks = Looks::new();
        let first = looks.add("pond", &[("me", 30), ("you", 40)], "frogs");
        assert_eq!(first[0], [-1, 7, 0, 3, 0]);
        assert_eq!(
            first[1..],
            [[-2, 3, 0, 0, 0], [0, 1, 30, 0, 0], [1, 1, 40, 0, 0]]
        );
        let nothing: [[i32; 5]; 0] = [];
        assert_eq!(
            looks.add("pond", &[("me", 30), ("you", 40)], "frogs"),
            nothing
        );
        let later = looks.add("pond", &[("me", 30), ("you", 41)], "toads");
        assert_eq!(later[1..], [[-2, 3, 1, 0, 0], [1, 1, 41, 0, 0]]);
        assert_eq!(looks.log.texts.file(), b"frogs\ntoads\n");
    }

    #[test]
    fn an_event_is_written_each_time() {
        let mut log = Log::new(Vec::new(), Vec::new());
        let mut now = Captures::default();
        let samples = [sample("me", "pond")];
        let mut ids = Ids::default();
        ids.capture(UnixTime::default(), &samples, &mut now)
            .unwrap();
        let (capture, entries) = now.get(0);
        let value = [7, 3, 0].map(Word::Number);
        let note = Fact {
            player: Some(0),
            channel: Channel::Note,
            value,
        };
        let notes = [note];
        let sizes = [(); 2].map(|()| log.add(capture, entries, &notes).unwrap());
        assert_eq!(sizes, [40; 2]);
    }

    #[test]
    fn everything_is_new_again_after_returning_and_on_another_map() {
        let mut looks = Looks::new();
        looks.add("pond", &[("me", 30), ("you", 40)], "frogs");
        assert_eq!(looks.add("pond", &[("me", 30)], "frogs").len(), 0);
        let returned = looks.add("pond", &[("me", 30), ("you", 40)], "frogs");
        assert_eq!(returned[1..], [[1, 1, 40, 0, 0]]);
        let moved = looks.add("city", &[("me", 30), ("you", 40)], "frogs");
        assert_eq!(moved[0], [-1, 7, 0, 3, 1]);
    }
}
