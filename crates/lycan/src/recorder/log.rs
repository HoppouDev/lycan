//! Writes what changes about players and the world into the files of a recording.

use std::collections::HashMap;
use std::io::Write;

use lycan_recording::change::{Change, Channel};
use lycan_recording::format::{Capture, Entry};
use lycan_recording::{Captures, MapId, PlayerId, turn};

use crate::facts::{Facts, Thing, Word};
use crate::ids::{self, Names};

/// Writes only what is different from before, and the texts that this refers to.
#[derive(Debug)]
pub(super) struct Log<W> {
    changes: W,
    texts: Names<W>,
    /// Has what was written last, with nobody as the player for the world.
    ///
    /// The number is that of the name, for a channel whose names count on their own.
    known: HashMap<(Option<PlayerId>, Channel, u32), [u32; 3]>,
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
    ///
    /// The last argument has the things whose turns count.
    pub(super) fn add(
        &mut self,
        capture: &Capture,
        entries: &[Entry],
        facts: &Facts,
        turned: &[Thing],
    ) -> Result<usize, ids::Error> {
        let players: Vec<PlayerId> = entries.iter().filter_map(Entry::player).collect();
        if self.map != Some(capture.map()) {
            self.map = Some(capture.map());
            self.known.clear();
        }
        // Everything about somebody who returns is new again.
        self.known
            .retain(|(player, ..), _| player.is_none_or(|player| players.contains(&player)));

        let mut found = Vec::new();
        for fact in &facts.list {
            let player = fact.player.map(|index| players[index]);
            let mut value = [0; 3];
            for (number, word) in value.iter_mut().zip(&fact.value) {
                *number = match word {
                    Word::Number(number) => *number,
                    Word::Text(text) => self.texts.id(text)? as u32,
                    Word::Player(index) => players[*index].index() as u32,
                };
            }
            found.push((player, fact.channel, value));
        }
        for (player, motion) in &facts.motions {
            let (channel, value) =
                motion.write(|text| self.texts.id(text).map(|line| line as u32))?;
            found.push((Some(players[*player]), channel, value));
        }
        for thing in &facts.things {
            for motion in &thing.motions {
                let motion = motion.clone().of_thing(&thing.name);
                let (channel, value) =
                    motion.write(|text| self.texts.id(text).map(|line| line as u32))?;
                found.push((None, channel, value));
            }
        }
        for thing in turned {
            let name = self.texts.id(&thing.name)? as u32;
            let [first, second] = turn::write(thing.turn);
            found.push((None, Channel::ThingTurn, [name, first, second]));
        }
        found.retain(|(player, channel, value)| {
            let name = if channel.is_named() { value[0] } else { 0 };
            let place = (*player, *channel, name);
            channel.is_event() || self.known.insert(place, *value) != Some(*value)
        });
        if found.is_empty() {
            return Ok(0);
        }
        self.buffer.clear();
        let slots = found.into_iter();
        let slots =
            slots.map(|(player, channel, value)| Change::new(player, channel, value).into());
        self.buffer.push(capture.time(), capture.map(), slots);
        // A single write keeps the changes whole when the program is stopped.
        self.changes.write_all(self.buffer.as_bytes())?;
        Ok(self.buffer.as_bytes().len())
    }

    /// Returns the texts that were written.
    #[cfg(test)]
    pub(super) fn texts(&self) -> &Names<W> {
        &self.texts
    }
}

#[cfg(test)]
mod tests {
    use lycan_recording::UnixTime;
    use lycan_recording::motion::{Motion, Setting};

    use super::*;
    use crate::facts::Fact;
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
            let mut list = vec![fact(None, Channel::ServerName, server)];
            let pings = pings.iter().enumerate();
            list.extend(
                pings.map(|(player, (_, ping))| {
                    fact(Some(player), Channel::Ping, Word::Number(*ping))
                }),
            );
            let facts = Facts {
                list,
                ..Facts::default()
            };
            let (capture, entries) = now.get(0);
            let size = self.log.add(capture, entries, &facts, &[]).unwrap();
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
        let notes = Facts {
            list: vec![note],
            ..Facts::default()
        };
        let sizes = [(); 2].map(|()| log.add(capture, entries, &notes, &[]).unwrap());
        assert_eq!(sizes, [40; 2]);
    }

    #[test]
    fn each_name_of_a_motion_counts_on_its_own() {
        let mut log = Log::new(Vec::new(), Vec::new());
        let mut now = Captures::default();
        let mut ids = Ids::default();
        ids.capture(UnixTime::default(), &[sample("me", "pond")], &mut now)
            .unwrap();
        let (capture, entries) = now.get(0);
        let mut slots = |speed: f32, wet: f32| {
            let motions = [("move_speed", speed), ("wet", wet)].map(|(name, number)| {
                let value = Setting::Number(number);
                let name = name.into();
                (0, Motion::Value { name, value })
            });
            let facts = Facts {
                motions: motions.into(),
                ..Facts::default()
            };
            log.add(capture, entries, &facts, &[]).unwrap() / size_of::<Change>()
        };
        // The capture itself takes a slot, too.
        assert_eq!(slots(0.0, 0.0), 3);
        assert_eq!(slots(0.0, 0.0), 0);
        assert_eq!(slots(200.0, 0.0), 2);
        assert_eq!(slots(200.0, 1.0), 2);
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
