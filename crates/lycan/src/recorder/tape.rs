//! Writes where players and things are into a recording.

use std::collections::HashMap;
use std::io;

use glam::{EulerRot, Quat, Vec3};
use lycan_recording::format::Entry;
use lycan_recording::{Added, Captures, Cut, Look, PlayerId, UnixTime, Writer};

use super::Error;
use super::log::Log;
use crate::facts::{Facts, Thing};
use crate::ids::{Ids, Names};
use crate::players::Sample;

/// Is how far in inches something has to move until it is written again.
const MOVED: f32 = 0.5;
/// Is how far in radians something has to turn for the same.
const TURNED: f32 = 0.5_f32.to_radians();
/// Is after how many captures things are written even if none of them moved.
const PAUSE: u32 = 5;

/// Writes captures, the names that their ids stand for, what else changed, and where things are.
#[derive(Debug)]
pub(crate) struct Tape<F> {
    started: UnixTime,
    file: Writer<F>,
    ids: Ids,
    log: Log,
    thing_names: Names,
    /// Has where things were and how they were turned when they were written last.
    last: HashMap<String, (Vec3, Quat)>,
    /// Counts the captures since then.
    pause: u32,
    /// Keeps its memory from one capture to the next, like the other one.
    places: Captures,
    things: Captures,
}

impl<F: Cut> Tape<F> {
    /// Starts a recording in an empty file.
    pub(crate) fn new(started: UnixTime, file: F) -> io::Result<Self> {
        Ok(Tape {
            started,
            file: Writer::new(file)?,
            ids: Ids::default(),
            log: Log::default(),
            thing_names: Names::default(),
            last: HashMap::new(),
            pause: 0,
            places: Captures::default(),
            things: Captures::default(),
        })
    }

    /// Writes a capture of all players with what else was found, and nothing when there are none.
    pub(crate) fn add(
        &mut self,
        time: UnixTime,
        samples: &[Sample],
        facts: &Facts,
    ) -> Result<(), Error> {
        if samples.is_empty() {
            return Ok(());
        }
        let found = if self.is_due(&facts.things) {
            &facts.things[..]
        } else {
            &[]
        };
        self.places.clear();
        self.ids.capture(time, samples, &mut self.places)?;
        let (capture, entries) = self.places.get(0);
        let changes = self.log.add(capture, entries, facts, found);

        let mut things = Vec::new();
        for thing in found {
            // A recording can go on without the things that no id is left for.
            if let Some(id) = PlayerId::new(self.thing_names.id(&thing.name)) {
                things.push(Entry::new(id, thing.position, yaw(thing.turn)));
            }
        }
        self.things.clear();
        if !things.is_empty() {
            self.things.push(time, capture.map(), things);
        }
        self.file.add(Look {
            maps: self.ids.maps(),
            places: Added {
                captures: &self.places,
                names: self.ids.names(),
            },
            changes,
            things: Added {
                captures: &self.things,
                names: self.thing_names.all(),
            },
        })?;
        Ok(())
    }

    /// Returns whether things have to be written now, and remembers how they are then.
    fn is_due(&mut self, things: &[Thing]) -> bool {
        let is_still = |thing: &Thing| {
            let last = self.last.get(&thing.name);
            last.is_some_and(|(position, turn)| {
                position.distance(thing.position) <= MOVED
                    && turn.angle_between(thing.turn) <= TURNED
            })
        };
        self.pause += 1;
        if self.pause < PAUSE && self.last.len() == things.len() && things.iter().all(is_still) {
            return false;
        }
        self.pause = 0;
        let places = things.iter();
        self.last = places
            .map(|thing| (thing.name.clone(), (thing.position, thing.turn)))
            .collect();
        true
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
            self.file.size() as f64 / 1e6,
        )
    }
}

/// Returns which way something faces, in degrees from -180 to 180 with 0 along +x and 90 along +y.
fn yaw(turn: Quat) -> f32 {
    turn.to_euler(EulerRot::ZYX).0.to_degrees()
}

#[cfg(test)]
mod tests {
    use std::f32::consts::FRAC_PI_2;
    use std::io::Cursor;
    use std::time::Duration;

    use lycan_recording::motion::{Motion, Setting};
    use lycan_recording::{Recording, Stored, place};

    use super::*;
    use crate::facts::Thing;
    use crate::players::tests::sample;

    fn tape() -> Tape<Cursor<Vec<u8>>> {
        Tape::new(UnixTime::default(), Cursor::default()).unwrap()
    }

    /// Opens what was written so far, as if the recorder was stopped now.
    fn open(tape: &Tape<Cursor<Vec<u8>>>) -> Stored {
        Stored::new(tape.file.file().get_ref().clone()).unwrap()
    }

    /// Returns the map, the ids and the places of each capture.
    fn captures(recording: &Recording) -> Vec<(usize, Vec<usize>, Vec<Vec3>)> {
        let all = (0..recording.len()).map(|index| recording.capture(index));
        let ids = |entries: &[Entry]| entries.iter().filter_map(Entry::player).collect::<Vec<_>>();
        all.map(|(capture, entries)| {
            let ids = ids(entries).into_iter().map(PlayerId::index).collect();
            let places = entries.iter().map(Entry::place).collect();
            (capture.map().index(), ids, places)
        })
        .collect()
    }

    #[test]
    fn a_recorder_can_be_stopped_after_each_capture() {
        let mut tape = tape();
        let looks = [&["me", "you"][..], &[], &["me"], &["me", "new", "you"]];
        let ids = [vec![0, 1], vec![0], vec![0, 2, 1]];
        for (names, count) in looks.iter().zip([1, 1, 2, 3]) {
            let samples: Vec<Sample> = names.iter().map(|name| sample(name, "pond")).collect();
            tape.add(UnixTime::from_millis(7), &samples, &Facts::default())
                .unwrap();
            let recording = open(&tape).recording().unwrap();
            let found = captures(&recording).into_iter().map(|(_, ids, _)| ids);
            assert_eq!(found.collect::<Vec<_>>(), ids[..count]);
        }
        let recording = open(&tape).recording().unwrap();
        assert_eq!(recording.names(), ["me", "you", "new"]);
        assert_eq!(recording.maps(), ["pond"]);
        let (capture, entries) = recording.capture(0);
        assert_eq!(capture.time(), UnixTime::from_millis(7));
        assert_eq!(entries[1].place(), place(Vec3::new(1.0, 2.0, 3.0)));
        assert_eq!(entries[1].yaw(), -90.0);
    }

    #[test]
    fn things_are_written_like_players_when_there_are_some() {
        let mut tape = tape();
        let thing = |name: &str, x| Thing {
            name: name.to_owned(),
            position: Vec3::new(x, 2.0, 3.0),
            model: None,
            turn: Quat::from_rotation_z(FRAC_PI_2),
            motions: Vec::new(),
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
        let things = open(&tape).things().unwrap();
        assert_eq!(things.names(), [shell, duck]);
        let at = |x| place(Vec3::new(x, 2.0, 3.0));
        let found = captures(&things);
        assert_eq!(found[0], (0, vec![0, 1], vec![at(1.0), at(4.0)]));
        assert_eq!(found[1], (0, vec![1], vec![at(5.0)]));
        assert_eq!(found.len(), 2);
        assert_eq!(things.capture(1).1[0].yaw(), 90.0);
    }

    #[test]
    fn things_are_written_when_they_move() {
        let mut tape = tape();
        let mut captures = |x: f32, angle: f32, count: u32| {
            let before = open(&tape).things().unwrap().len();
            for _ in 0..count {
                let steer = Motion::Value {
                    name: "steer".into(),
                    value: Setting::Number(x),
                };
                let duck = Thing {
                    name: "duck 3f2a91c0".to_owned(),
                    model: None,
                    position: Vec3::X * x,
                    turn: Quat::from_rotation_x(angle.to_radians()),
                    motions: vec![steer],
                };
                let facts = Facts {
                    things: vec![duck],
                    ..Facts::default()
                };
                let samples = [sample("me", "pond")];
                tape.add(UnixTime::default(), &samples, &facts).unwrap();
            }
            open(&tape).things().unwrap().len() - before
        };
        assert_eq!(captures(1.0, 0.0, 1), 1);
        assert_eq!(captures(1.0, 0.0, 4), 0);
        assert_eq!(captures(1.0, 0.0, 1), 1);
        assert_eq!(captures(1.4, 0.4, 1), 0);
        assert_eq!(captures(2.0, 0.4, 1), 1);
        assert_eq!(captures(2.0, 1.0, 1), 1);
        let changes = open(&tape).changes().unwrap();
        assert_eq!(changes.texts(), ["duck 3f2a91c0/steer", "duck 3f2a91c0"]);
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
