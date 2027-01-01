//! Writes recordings, also while they go on.

use std::fs::File;
use std::io::{self, Cursor, Seek, SeekFrom, Write};
use std::time::Duration;

use crate::capture::Captures;
use crate::format::START;
use crate::packet::{Part, pack};
use crate::time::UnixTime;

/// Is how much time a packet has, which is long enough to pack well and short enough to lose.
const LENGTH: Duration = Duration::from_secs(30);

/// Is a file that can lose its end.
pub trait Cut: Write + Seek {
    /// Removes everything after this many bytes.
    ///
    /// # Errors
    ///
    /// Fails when the file can't be changed.
    fn cut(&mut self, size: u64) -> io::Result<()>;
}

impl Cut for File {
    fn cut(&mut self, size: u64) -> io::Result<()> {
        self.set_len(size)
    }
}

/// Is a file in memory, which tests need.
impl Cut for Cursor<Vec<u8>> {
    fn cut(&mut self, size: u64) -> io::Result<()> {
        self.get_mut().truncate(size as usize);
        Ok(())
    }
}

/// Is what a moment adds to one of the lists in a recording.
#[derive(Clone, Copy, Debug)]
pub struct Added<'a> {
    /// Are the new captures, which are mostly one or none.
    pub captures: &'a Captures,
    /// Are all names until now without any line breaks, of which the recording takes the new ones.
    pub names: &'a [String],
}

/// Is what a moment adds to a recording.
#[derive(Clone, Copy, Debug)]
pub struct Look<'a> {
    /// Are the names of all maps until now.
    pub maps: &'a [String],
    /// Has everyone with their place, and has to have a capture.
    pub places: Added<'a>,
    /// Has what else changed, with its texts.
    pub changes: Added<'a>,
    /// Has where animals and other things are.
    pub things: Added<'a>,
}

/// Writes a recording that is whole at any time.
///
/// Each capture is in the file at once, in a packet of its own.
/// After half a minute, a single packet takes the place of all of them, and is much smaller.
#[derive(Debug)]
pub struct Writer<F> {
    file: F,
    /// Is where the packet begins that will take the place of those after it.
    settled: u64,
    /// Is where the file ends.
    size: u64,
    maps: Vec<String>,
    /// Has everything since then.
    parts: [Part; 3],
}

impl<F: Cut> Writer<F> {
    /// Starts a recording in an empty file.
    ///
    /// # Errors
    ///
    /// Fails when the file can't be written.
    pub fn new(mut file: F) -> io::Result<Self> {
        file.write_all(&START)?;
        let size = START.len() as u64;
        Ok(Writer {
            file,
            settled: size,
            size,
            maps: Vec::new(),
            parts: Default::default(),
        })
    }

    /// Adds a moment, which must not be earlier than the last one.
    ///
    /// # Errors
    ///
    /// Fails when the file can't be written.
    pub fn add(&mut self, look: Look) -> io::Result<()> {
        if look.places.captures.is_empty() {
            return Ok(());
        }
        let time = look.places.captures.get(0).0.time();
        if self
            .begin()
            .is_some_and(|begin| time.since(begin) >= LENGTH)
        {
            self.settle()?;
        }
        self.maps = look.maps.to_vec();
        let added = [look.places, look.changes, look.things];
        let mut parts = added.iter().zip(&mut self.parts).map(|(added, part)| {
            let known = part.first + part.names.len();
            let new = added.names.get(known..).unwrap_or_default();
            part.names.extend_from_slice(new);
            part.captures.append(added.captures);
            Part {
                captures: added.captures.clone(),
                first: known,
                names: new.to_vec(),
            }
        });
        let parts: [Part; 3] = std::array::from_fn(|_| parts.next().unwrap_or_default());
        // A single write keeps the packet whole when the program is stopped.
        let packet = pack(&self.maps, parts.each_ref())?;
        self.file.write_all(&packet)?;
        self.size += packet.len() as u64;
        Ok(())
    }

    /// Returns how many bytes the file has.
    pub fn size(&self) -> u64 {
        self.size
    }

    /// Returns the file, as it would be if the recorder was stopped now.
    #[cfg(any(test, feature = "samples"))]
    pub fn file(&self) -> &F {
        &self.file
    }

    /// Packs the last part as well, and returns the file.
    ///
    /// # Errors
    ///
    /// Fails when the file can't be written.
    pub fn finish(mut self) -> io::Result<F> {
        self.settle()?;
        Ok(self.file)
    }

    /// Returns the time of the first capture that is not settled.
    fn begin(&self) -> Option<UnixTime> {
        let places = &self.parts[0].captures;
        (!places.is_empty()).then(|| places.get(0).0.time())
    }

    /// Replaces all small packets by a single one.
    fn settle(&mut self) -> io::Result<()> {
        if self.begin().is_none() {
            return Ok(());
        }
        let packet = pack(&self.maps, self.parts.each_ref())?;
        self.file.seek(SeekFrom::Start(self.settled))?;
        self.file.write_all(&packet)?;
        self.settled += packet.len() as u64;
        self.size = self.settled;
        self.file.cut(self.size)?;
        for part in &mut self.parts {
            part.first += part.names.len();
            part.names.clear();
            part.captures.clear();
        }
        Ok(())
    }
}
