//! Loads recordings from their files.

use std::path::Path;
use std::{fs, mem};

use bytemuck::allocation::zeroed_vec;
use rayon::prelude::*;

use crate::capture::Captures;
use crate::change::Changes;
use crate::error::Error;
use crate::format::{Entry, START};
use crate::packet::{List, Packet, find_all};
use crate::recording::Recording;

/// Has the bytes of a recording, from which its parts can be unpacked.
#[derive(Debug)]
pub struct Stored(Vec<u8>);

impl Stored {
    /// Reads the recording in a file.
    ///
    /// The recorder may still run, or may have been stopped at any time.
    ///
    /// # Errors
    ///
    /// Fails when the file can't be read, or is no recording of this version.
    pub fn open(path: &Path) -> Result<Self, Error> {
        Stored::new(fs::read(path)?)
    }

    /// Takes the bytes of a file.
    ///
    /// # Errors
    ///
    /// Fails when they are no recording of this version.
    pub fn new(bytes: Vec<u8>) -> Result<Self, Error> {
        check_start(&bytes)?;
        Ok(Stored(bytes))
    }

    /// Returns where everyone was, up to the last whole capture.
    ///
    /// # Errors
    ///
    /// Fails when a capture does not start where it should.
    pub fn recording(&self) -> Result<Recording, Error> {
        let (captures, names) = self.load(List::Places)?;
        Ok(Recording::new(captures, names, self.maps()))
    }

    /// Returns what else changed.
    ///
    /// # Errors
    ///
    /// Fails when a capture does not start where it should.
    pub fn changes(&self) -> Result<Changes, Error> {
        let (captures, texts) = self.load(List::Changes)?;
        Ok(Changes::new(captures, texts))
    }

    /// Returns where animals and other things were, each with its name.
    ///
    /// # Errors
    ///
    /// Fails when a capture does not start where it should.
    pub fn things(&self) -> Result<Recording, Error> {
        let (captures, names) = self.load(List::Things)?;
        Ok(Recording::new(captures, names, self.maps()))
    }

    /// Counts the bytes that can't be read, which are only a few at the end if a recorder was stopped hard.
    pub fn lost(&self) -> usize {
        find_all(&self.0[START.len()..]).1
    }

    fn packets(&self) -> Vec<Packet<'_>> {
        find_all(&self.0[START.len()..]).0
    }

    fn maps(&self) -> Vec<String> {
        self.packets().last().map(Packet::maps).unwrap_or_default()
    }

    /// Unpacks a list from all packets at once.
    fn load(&self, list: List) -> Result<(Captures, Vec<String>), Error> {
        let packets = self.packets();
        let sizes: Vec<usize> = packets.iter().map(|packet| packet.slots(list)).collect();
        // Hours of a recording fill most of a gigabyte, so there is only this one.
        let mut slots: Vec<Entry> = zeroed_vec(sizes.iter().sum());
        let mut rest = &mut slots[..];
        let mut jobs = Vec::with_capacity(packets.len());
        for (packet, size) in packets.iter().zip(&sizes) {
            let (own, later) = mem::take(&mut rest).split_at_mut(*size);
            jobs.push((packet, own));
            rest = later;
        }
        let found: Vec<_> = jobs
            .into_par_iter()
            .map(|(packet, slots)| packet.unpack(list, slots))
            // Each name takes at least a byte, so only a broken file has more of them.
            .map(|found| found.filter(|(first, new)| first + new.len() <= self.0.len()))
            .collect();

        let mut names: Vec<String> = Vec::new();
        for (first, new) in found.iter().flatten() {
            // The names of a packet that is lost stay empty, so that all others keep their ids.
            names.resize(names.len().max(first + new.len()), String::new());
            names[*first..first + new.len()].clone_from_slice(new);
        }
        let mut end = slots.len();
        for (found, size) in found.iter().zip(&sizes).rev() {
            if found.is_none() {
                slots.drain(end - size..end);
            }
            end -= size;
        }
        Ok((Captures::read(slots)?, names))
    }
}

/// Checks that a file starts like a recording of this version.
pub(crate) fn check_start(bytes: &[u8]) -> Result<(), Error> {
    let (name, version) = START.split_at(START.len() - 2);
    match bytes.get(..START.len()) {
        Some(start) if start == START => Ok(()),
        Some(start) if start.starts_with(name) && start[name.len()..] != *version => {
            Err(Error::Version)
        }
        _ => Err(Error::Foreign),
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use glam::Vec3;

    use super::*;
    use crate::change::{Change, Channel};
    use crate::folder::outline;
    use crate::samples::{captures, wild};
    use crate::writer::{Added, Look, Writer};

    /// Is how many captures the recorder takes in half a minute.
    const PACKET: usize = 600;

    /// Returns a single capture of others.
    fn one(captures: &Captures, index: usize) -> Captures {
        let (capture, entries) = captures.get(index);
        let mut one = Captures::default();
        one.push(capture.time(), capture.map(), entries.iter().copied());
        one
    }

    /// Returns the changes of each third capture, with a text of its own for each.
    fn changes(captures: &Captures) -> Captures {
        let mut changes = Captures::default();
        for index in (0..captures.len()).step_by(3) {
            let capture = captures.get(index).0;
            let text = (index / 3) as u32;
            let change = Change::new(Some(1.into()), Channel::Joined, [text, 0, u32::MAX]);
            changes.push(capture.time(), capture.map(), [change.into()]);
        }
        changes
    }

    /// Writes captures like the recorder, and returns the file after each of them.
    fn write(captures: &Captures, mut see: impl FnMut(&[u8])) -> Vec<u8> {
        let changes = changes(captures);
        let mut file = Writer::new(Cursor::default()).unwrap();
        for index in 0..captures.len() {
            let places = one(captures, index);
            let changed = match index % 3 {
                0 => one(&changes, index / 3),
                _ => Captures::default(),
            };
            let names = |count: usize, kind: &str| -> Vec<String> {
                (0..count).map(|name| format!("{kind} {name}")).collect()
            };
            file.add(Look {
                maps: &names(1 + index / 9, "map"),
                places: Added {
                    captures: &places,
                    names: &names(20.min(1 + index), "player"),
                },
                changes: Added {
                    captures: &changed,
                    names: &names(1 + index / 3, "text"),
                },
                things: Added {
                    captures: &places,
                    names: &names(1 + index / 50, "thing"),
                },
            })
            .unwrap();
            see(file.file().get_ref());
        }
        file.file().get_ref().clone()
    }

    /// Returns the bytes of all captures in a recording.
    fn slots(recording: &Recording) -> Vec<u8> {
        let all = (0..recording.len()).map(|index| recording.capture(index));
        let mut captures = Captures::default();
        for (capture, entries) in all {
            captures.push(capture.time(), capture.map(), entries.iter().copied());
        }
        captures.as_bytes().to_vec()
    }

    fn open(bytes: &[u8]) -> Stored {
        Stored::new(bytes.to_vec()).unwrap()
    }

    #[test]
    fn a_recording_comes_back_bit_for_bit_after_each_capture() {
        let captures = wild(2 * PACKET as u64 + 7);
        let mut sizes = Vec::new();
        let bytes = write(&captures, |bytes| sizes.push(bytes.len()));
        let stored = open(&bytes);
        let recording = stored.recording().unwrap();
        assert!(slots(&recording) == captures.as_bytes());
        assert!(slots(&stored.things().unwrap()) == captures.as_bytes());
        assert_eq!(recording.names().len(), 20);
        assert_eq!(recording.names()[19], "player 19");
        assert_eq!(recording.maps().last().unwrap(), "map 134");
        let found = stored.changes().unwrap();
        assert_eq!(found.len(), captures.len().div_ceil(3));
        for index in 0..found.len() {
            let text = found.get(index).1[0].value()[0];
            assert_eq!(found.texts()[text as usize], format!("text {index}"));
        }
        assert_eq!(stored.lost(), 0);
        let settled = sizes.windows(2).filter(|pair| pair[1] < pair[0]);
        assert_eq!(
            settled.count(),
            2,
            "both full packets should replace others"
        );
    }

    #[test]
    fn a_file_cut_anywhere_keeps_all_whole_captures() {
        let mut ends = Vec::new();
        let bytes = write(&wild(5), |bytes| ends.push(bytes.len()));
        for cut in START.len()..=bytes.len() {
            let whole = ends.iter().filter(|end| **end <= cut).count();
            let count = open(&bytes[..cut]).recording().unwrap().len();
            assert_eq!(count, whole, "in {cut} bytes");
        }
    }

    #[test]
    fn a_broken_packet_only_costs_itself() {
        let captures = wild(3 * PACKET as u64 + 1);
        let mut bytes = write(&captures, |_| ());
        let size = Packet::size(&bytes[START.len()..]).unwrap();
        let second = START.len() + size;
        bytes[second + 1000] ^= 1;
        let stored = open(&bytes);
        let recording = stored.recording().unwrap();
        assert_eq!(recording.len(), 2 * PACKET + 1);
        let time = |index| recording.capture(index).0.time();
        assert_eq!(time(PACKET), captures.get(2 * PACKET).0.time());
        assert!(stored.lost() > 1000);
        let texts = stored.changes().unwrap().texts().to_vec();
        assert_eq!(texts[PACKET / 3 + 5], "", "a lost text should stay empty");
        assert_eq!(texts[PACKET], format!("text {PACKET}"));
    }

    #[test]
    fn a_replacement_that_was_cut_off_doubles_nothing() {
        let captures = wild(PACKET as u64 + 1);
        let mut small = Vec::new();
        let bytes = write(&captures, |bytes| {
            if small.len() < bytes.len() {
                small = bytes.to_vec();
            }
        });
        let size = Packet::size(&bytes[START.len()..]).unwrap();
        let end = START.len() + size;
        let mut left = small.clone();
        left[..end].copy_from_slice(&bytes[..end]);
        assert_eq!(open(&left).recording().unwrap().len(), PACKET);

        // Only what was overwritten is lost if the new packet was not written to its end.
        let mut half = small;
        half[..end / 2].copy_from_slice(&bytes[..end / 2]);
        let count = open(&half).recording().unwrap().len();
        assert!((1..PACKET).contains(&count), "{count} captures are left");
    }

    #[test]
    fn an_outline_is_that_of_the_whole_file() {
        let path = std::env::temp_dir().join(format!("lycan-outline-{}", std::process::id()));
        let captures = wild(PACKET as u64 + 9);
        let bytes = write(&captures, |_| ());
        let last = captures.len() - 1;
        for (cut, last) in [(0, last), (1, last - 1)] {
            fs::write(&path, &bytes[..bytes.len() - cut]).unwrap();
            let outline = outline(&path).unwrap();
            assert_eq!(outline.begin, captures.get(0).0.time());
            assert_eq!(outline.end, captures.get(last).0.time());
            assert_eq!(outline.maps, open(&bytes).maps());
        }
        fs::write(&path, START).unwrap();
        assert!(matches!(outline(&path), Err(Error::Empty)));
        fs::write(&path, b"").unwrap();
        assert!(matches!(outline(&path), Err(Error::Foreign)));
        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn other_files_are_no_recordings() {
        for bytes in [&b""[..], b"lycan", b"something else"] {
            let error = Stored::new(bytes.to_vec()).unwrap_err();
            assert!(matches!(error, Error::Foreign));
        }
        let newer = Stored::new(b"lycan\0\x03\0".to_vec());
        assert!(matches!(newer, Err(Error::Version)));
        assert!(open(&START).recording().unwrap().is_empty());
    }

    #[test]
    fn a_crowd_that_stands_still_needs_hardly_any_room() {
        let people: Vec<_> = (0..60)
            .map(|person| (person, Vec3::splat(person as f32 * 1.7)))
            .collect();
        let samples: Vec<_> = (0..=PACKET as u64)
            .map(|index| (1_798_233_756_000 + index * 50, 0, &people[..]))
            .collect();
        let captures = captures(&samples);
        let mut file = Writer::new(Cursor::default()).unwrap();
        for index in 0..captures.len() {
            let none = Captures::default();
            let none = Added {
                captures: &none,
                names: &[],
            };
            file.add(Look {
                maps: &[],
                places: Added {
                    captures: &one(&captures, index),
                    names: &[],
                },
                changes: none,
                things: none,
            })
            .unwrap();
        }
        let size = file.finish().unwrap().into_inner().len();
        let share = captures.as_bytes().len() / size;
        assert!(share > 100, "the file is only {share} times smaller");
    }
}
