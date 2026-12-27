//! Turns what players do into captures, in a file or in memory.
//!
//! [`lycan_recording::format`] describes them.

use std::io::{self, Write};
use std::time::Duration;

use lycan_recording::format::{Capture, Entry, MARKER};
use mat::bytemuck::allocation::pod_collect_to_vec;
use mat::bytemuck::bytes_of;

use crate::players::Sample;

/// Writes captures, and the names that their ids stand for.
#[derive(Debug, Default)]
pub struct Tape<W> {
    started: Duration,
    captures: W,
    players: Names<W>,
    maps: Names<W>,
    /// Keeps its memory from one capture to the next.
    buffer: Vec<u8>,
    /// Counts the bytes of all captures.
    size: u64,
}

impl<W: Write> Tape<W> {
    pub(crate) fn new(started: Duration, [captures, players, maps]: [W; 3]) -> Self {
        Tape {
            started,
            captures,
            players: Names::new(players),
            maps: Names::new(maps),
            buffer: Vec::new(),
            size: 0,
        }
    }

    /// Adds a capture of all players at a unix time, and nothing when there are none.
    ///
    /// # Errors
    ///
    /// Fails when it can't be written, which can't happen in memory.
    pub fn add(&mut self, time: Duration, samples: &[Sample]) -> io::Result<()> {
        let Some(first) = samples.first() else {
            return Ok(());
        };
        let capture = Capture {
            marker: MARKER,
            unix_ms: time.as_millis() as u64,
            players: samples.len() as u32,
            map: self.maps.id(&first.scene)? as u32,
        };
        let ids = self.ids(samples)?;
        self.buffer.clear();
        self.buffer.extend_from_slice(bytes_of(&capture));
        for (sample, id) in samples.iter().zip(ids) {
            let [x, y, z] = sample.position.to_array();
            let entry = Entry {
                player: id as i32,
                x,
                y,
                z,
                r: sample.yaw,
            };
            self.buffer.extend_from_slice(bytes_of(&entry));
        }
        // A single write keeps the capture whole when the program is stopped.
        self.captures.write_all(&self.buffer)?;
        self.size += self.buffer.len() as u64;
        Ok(())
    }

    /// Returns the id of a player, who gets one when they are new.
    ///
    /// # Errors
    ///
    /// Fails when the name can't be written, which can't happen in memory.
    pub fn player(&mut self, name: &str) -> io::Result<usize> {
        self.players.id(name)
    }

    /// Returns the ids of everyone at one moment, which all differ.
    ///
    /// People can have the same name, and then all but the first get a number behind it.
    ///
    /// # Errors
    ///
    /// Fails when a name can't be written, which can't happen in memory.
    pub fn ids(&mut self, samples: &[Sample]) -> io::Result<Vec<usize>> {
        // shortcut: whoever is first can change when one of them leaves, use Steam ids to prevent it.
        let mut ids = Vec::with_capacity(samples.len());
        for sample in samples {
            let mut id = self.players.id(&sample.name)?;
            let mut number = 1;
            while ids.contains(&id) {
                number += 1;
                id = self.players.id(&format!("{} ({number})", sample.name))?;
            }
            ids.push(id);
        }
        Ok(ids)
    }

    /// Describes how the recording is going.
    pub(crate) fn status(&self, time: Duration, players: usize) -> String {
        let seconds = time.saturating_sub(self.started).as_secs();
        format!(
            "{}:{:02}:{:02}  {players} players, {} seen, {:.1} MB",
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60,
            self.players.names.len(),
            self.size as f64 / 1e6,
        )
    }
}

impl Tape<Vec<u8>> {
    /// Takes the captures out, in the way that a recording has them, and keeps the ids of names.
    pub fn take(&mut self) -> Vec<Entry> {
        // Bytes may start anywhere in memory, but entries may not.
        let slots = pod_collect_to_vec(&self.captures);
        self.captures.clear();
        slots
    }

    /// Returns the name of each player at their id.
    pub fn names(&self) -> &[String] {
        &self.players.names
    }
}

/// Gives each name an id that stays the same for the whole recording.
#[derive(Debug, Default)]
struct Names<W> {
    /// Has each name at its id.
    names: Vec<String>,
    file: W,
}

impl<W: Write> Names<W> {
    fn new(file: W) -> Self {
        Names {
            names: Vec::new(),
            file,
        }
    }

    /// Returns the id of `name`, which goes into the file when it is new.
    fn id(&mut self, name: &str) -> io::Result<usize> {
        if let Some(id) = self.names.iter().position(|known| known == name) {
            return Ok(id);
        }
        // Players choose their names, and a line break in one would shift the ids after it.
        let breaks_lines = |c: char| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}');
        let line = name.replace(breaks_lines, " ") + "\n";
        self.file.write_all(line.as_bytes())?;
        self.names.push(name.to_owned());
        Ok(self.names.len() - 1)
    }
}

#[cfg(test)]
mod tests {
    use glam::Vec3;
    use mat::Ptr64;

    use super::*;

    /// Is the size of a slot that programs which read recordings rely on.
    const SLOT: usize = 20;

    fn recording() -> Tape<Vec<u8>> {
        Tape::default()
    }

    fn sample(name: &str, scene: &str) -> Sample {
        Sample {
            name: name.to_owned(),
            scene: scene.to_owned(),
            is_local: false,
            position: Vec3::new(1.0, 2.0, 3.0),
            yaw: -90.0,
            network: Ptr64::new(0),
        }
    }

    /// Returns the number at a place in a slot, as another program would read it.
    fn int(bytes: &[u8], slot: usize, at: usize) -> i32 {
        let at = slot * SLOT + at;
        i32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
    }

    #[test]
    fn a_capture_has_the_documented_bytes() {
        let mut recording = recording();
        let time = Duration::from_millis(1_798_227_518_123);
        let samples = [sample("me", "pond"), sample("you", "pond")];
        recording.add(time, &samples).unwrap();

        let bytes = recording.captures.as_slice();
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
    fn ids_survive_leaving_and_changing_the_map() {
        let mut recording = recording();
        let mut add = |names: &[&str], scene| {
            let samples: Vec<Sample> = names.iter().map(|name| sample(name, scene)).collect();
            recording.add(Duration::ZERO, &samples).unwrap();
        };
        add(&["me", "you"], "pond");
        add(&["me"], "pond");
        add(&["me", "new", "you"], "city");

        let bytes = recording.captures.as_slice();
        let ids: Vec<i32> = (0..bytes.len() / SLOT)
            .map(|slot| int(bytes, slot, 0))
            .collect();
        assert_eq!(ids, [-1, 0, 1, -1, 0, -1, 0, 2, 1]);
        let maps = [0, 3, 5].map(|slot| int(bytes, slot, 16));
        assert_eq!(maps, [0, 0, 1]);
        assert_eq!(recording.players.file, b"me\nyou\nnew\n");
        assert_eq!(recording.maps.file, b"pond\ncity\n");
    }

    #[test]
    fn people_with_the_same_name_have_ids_of_their_own() {
        let mut tape = recording();
        let samples = ["me", "Alex", "Alex", "Alex (2)", "me"].map(|name| sample(name, "pond"));
        assert_eq!(tape.ids(&samples).unwrap(), [0, 1, 2, 3, 4]);
        assert_eq!(tape.ids(&samples).unwrap(), [0, 1, 2, 3, 4]);
        assert_eq!(
            tape.names(),
            ["me", "Alex", "Alex (2)", "Alex (2) (2)", "me (2)"]
        );
        tape.add(Duration::ZERO, &samples).unwrap();
        let players: Vec<i32> = tape.take()[1..].iter().map(|entry| entry.player).collect();
        assert_eq!(players, [0, 1, 2, 3, 4]);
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
    fn the_status_counts_hours_and_everyone_seen() {
        let mut recording = recording();
        let samples = [sample("me", "pond"), sample("you", "pond")];
        recording.add(Duration::ZERO, &samples).unwrap();
        let status = recording.status(Duration::from_secs(8 * 3600 + 62), 1);
        assert_eq!(status, "8:01:02  1 players, 2 seen, 0.0 MB");
    }

    #[test]
    fn captures_in_memory_can_be_taken_out_and_ids_stay() {
        let mut tape = recording();
        let time = Duration::from_millis(1500);
        tape.add(time, &[sample("me", "pond"), sample("you", "pond")])
            .unwrap();
        let slots = tape.take();
        assert_eq!((slots.len(), slots[2].player, slots[2].z), (3, 1, 3.0));
        tape.add(time, &[sample("you", "pond")]).unwrap();
        assert_eq!(tape.take()[1].player, 1);
        assert_eq!(tape.names(), ["me", "you"]);
    }
}
