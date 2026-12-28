//! Gives players and maps ids that stay the same for a whole recording.

use std::collections::HashMap;
use std::io::{self, Sink, Write};

use lycan_recording::format::Entry;
use lycan_recording::{Captures, MapId, PlayerId, UnixTime};
use thiserror::Error;

use crate::players::Sample;

/// Tells why someone or a map gets no id.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum Error {
    /// Means that there are more names than ids.
    #[error("there are too many names for one recording")]
    Full,
    /// Means that a new name can't be written.
    #[error(transparent)]
    Write(#[from] io::Error),
}

/// Knows the ids of all players and maps, and writes each new name into a file.
#[derive(Debug)]
pub struct Ids<W> {
    players: Names<W>,
    maps: Names<W>,
}

impl Default for Ids<Sink> {
    /// Creates ids whose names are only kept in memory.
    fn default() -> Self {
        Ids::new(io::sink(), io::sink())
    }
}

impl<W: Write> Ids<W> {
    pub(crate) fn new(players: W, maps: W) -> Self {
        Ids {
            players: Names::new(players),
            maps: Names::new(maps),
        }
    }

    /// Adds a capture of all players, and nothing when there are none.
    ///
    /// # Errors
    ///
    /// Fails when a new name can't be written, or when there are too many.
    pub fn capture(
        &mut self,
        time: UnixTime,
        samples: &[Sample],
        captures: &mut Captures,
    ) -> Result<(), Error> {
        let Some(first) = samples.first() else {
            return Ok(());
        };
        let map = MapId::new(self.maps.id(&first.scene)?).ok_or(Error::Full)?;
        let players = self.players(samples)?;
        let entry =
            |(sample, player): (&Sample, PlayerId)| Entry::new(player, sample.position, sample.yaw);
        captures.push(time, map, samples.iter().zip(players).map(entry));
        Ok(())
    }

    /// Returns the id of a player, who gets one when they are new.
    ///
    /// # Errors
    ///
    /// Fails when the name can't be written, or when there are too many.
    pub fn player(&mut self, name: &str) -> Result<PlayerId, Error> {
        PlayerId::new(self.players.id(name)?).ok_or(Error::Full)
    }

    /// Returns the ids of everyone at one moment, which all differ.
    ///
    /// People can have the same name, and then all but the first get a number behind it.
    ///
    /// # Errors
    ///
    /// Fails when a name can't be written, or when there are too many.
    pub fn players(&mut self, samples: &[Sample]) -> Result<Vec<PlayerId>, Error> {
        // Whoever is first can change when one of them leaves, which only Steam ids could prevent.
        let mut ids = Vec::with_capacity(samples.len());
        for sample in samples {
            let mut id = self.player(&sample.name)?;
            let mut number = 1;
            while ids.contains(&id) {
                number += 1;
                id = self.player(&format!("{} ({number})", sample.name))?;
            }
            ids.push(id);
        }
        Ok(ids)
    }

    /// Returns the name of each player at their id.
    pub fn names(&self) -> &[String] {
        &self.players.names
    }
}

/// Gives each name the number of its line.
#[derive(Debug)]
pub(crate) struct Names<W> {
    names: Vec<String>,
    lines: HashMap<String, usize>,
    file: W,
}

impl<W: Write> Names<W> {
    pub(crate) fn new(file: W) -> Self {
        Names {
            names: Vec::new(),
            lines: HashMap::new(),
            file,
        }
    }

    /// Returns the number of `name`, which goes into the file when it is new.
    pub(crate) fn id(&mut self, name: &str) -> io::Result<usize> {
        if let Some(id) = self.lines.get(name) {
            return Ok(*id);
        }
        // Players choose their names, and a line break in one would shift the ids after it.
        let breaks_lines = |c: char| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}');
        let line = name.replace(breaks_lines, " ") + "\n";
        self.file.write_all(line.as_bytes())?;
        let id = self.names.len();
        self.names.push(name.to_owned());
        self.lines.insert(name.to_owned(), id);
        Ok(id)
    }

    /// Returns what was written.
    #[cfg(test)]
    pub(crate) fn file(&self) -> &W {
        &self.file
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::players::tests::sample;

    #[test]
    fn ids_survive_leaving_and_changing_the_map() {
        let mut ids = Ids::new(Vec::new(), Vec::new());
        let mut captures = Captures::default();
        for (names, scene) in [
            (&["me", "you"][..], "pond"),
            (&["me"], "pond"),
            (&["me", "new", "you"], "city"),
        ] {
            let samples: Vec<Sample> = names.iter().map(|name| sample(name, scene)).collect();
            ids.capture(UnixTime::default(), &samples, &mut captures)
                .unwrap();
        }
        let found = [0, 1, 2].map(|index| {
            let (capture, entries) = captures.get(index);
            let players = entries.iter().filter_map(Entry::player);
            let players: Vec<usize> = players.map(PlayerId::index).collect();
            (capture.map().index(), players)
        });
        assert_eq!(found, [(0, vec![0, 1]), (0, vec![0]), (1, vec![0, 2, 1])]);
        assert_eq!(ids.players.file, b"me\nyou\nnew\n");
        assert_eq!(ids.maps.file, b"pond\ncity\n");
    }

    #[test]
    fn people_with_the_same_name_have_ids_of_their_own() {
        let mut ids = Ids::default();
        let samples = ["me", "Alex", "Alex", "Alex (2)", "me"].map(|name| sample(name, "pond"));
        for _ in 0..2 {
            let players = ids.players(&samples).unwrap();
            assert_eq!(players, [0, 1, 2, 3, 4].map(PlayerId::from));
        }
        assert_eq!(
            ids.names(),
            ["me", "Alex", "Alex (2)", "Alex (2) (2)", "me (2)"]
        );
    }

    #[test]
    fn a_name_with_line_breaks_stays_on_one_line() {
        let mut names = Names::new(Vec::new());
        assert_eq!(names.id("a\r\nb\u{2028}c").unwrap(), 0);
        assert_eq!(names.id("ü").unwrap(), 1);
        assert_eq!(names.id("a\r\nb\u{2028}c").unwrap(), 0);
        assert_eq!(names.file, "a  b c\nü\n".as_bytes());
    }

    #[test]
    fn more_names_than_ids_are_an_error() {
        let mut ids = Ids::default();
        for number in 0..=u16::MAX {
            ids.player(&number.to_string()).unwrap();
        }
        assert_eq!(ids.player("7").unwrap(), PlayerId::from(7));
        assert!(matches!(ids.player("new"), Err(Error::Full)));
    }
}
