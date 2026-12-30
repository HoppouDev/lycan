//! Records where every player is and what they do, for many hours if need be.
//!
//! [`lycan_recording::format`] describes the files.

pub mod background;
pub mod control;

mod log;
mod tape;

use std::fs::{self, File};
use std::io::{self, IsTerminal, Write};
use std::ops::ControlFlow;
use std::panic::resume_unwind;
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::thread::{sleep, spawn};
use std::time::Instant;

use lycan_recording::UnixTime;
use lycan_recording::format::RECORDINGS;
use thiserror::Error;

use self::tape::Tape;
use crate::clock::unix_time;
use crate::facts::Facts;
use crate::ids;
use crate::players::Sample;
use crate::session::{INTERVAL, LISTEN_INTERVAL, SEARCH_INTERVAL, Session, State};

/// Is how many readings can wait for the disk, which are those of almost a minute.
const WAITING: usize = 1000;

/// Has everything that was read at one moment.
struct Reading {
    time: UnixTime,
    samples: Arc<Vec<Sample>>,
    facts: Facts,
}

/// Tells why nothing is recorded any more.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum Error {
    /// Means that the game can't be read.
    #[error(transparent)]
    Game(#[from] crate::Error),
    /// Means that no files can be created for the recording.
    #[error(transparent)]
    Create(#[from] io::Error),
    /// Means that a capture can't be written.
    #[error(transparent)]
    Add(#[from] ids::Error),
}

/// Records every player until the program is stopped, also when the game closes and starts again.
///
/// # Errors
///
/// Fails when the recording can't be written, the game can't be read or an update changed its layout.
pub fn record() -> Result<(), Error> {
    let (sender, readings) = sync_channel(WAITING);
    // A busy disk can hold up a write for half a second, and reading has to go on meanwhile.
    let writer = spawn(move || write(readings));
    let read = read(&sender);
    // The writer ends without a sender, but still writes what was read before an error.
    drop(sender);
    let written = writer.join().unwrap_or_else(|panic| resume_unwind(panic));
    written.and(read).inspect_err(|_| show(""))
}

/// Reads every player until nobody writes them any more, also when the game closes and starts again.
fn read(readings: &SyncSender<Reading>) -> Result<(), Error> {
    let mut has_started = false;
    loop {
        match Session::find() {
            Err(e @ mat::Error::Denied { .. }) => return Err(Error::Game(e.into())),
            Err(e) => show(&format!("waiting for the game: {e}")),
            Ok(session) => {
                if follow(session, readings, &mut has_started)?.is_break() {
                    return Ok(());
                }
            }
        }
        sleep(SEARCH_INTERVAL);
    }
}

/// Reads the players in a running game until it closes, and breaks when nobody writes them any more.
fn follow(
    mut session: Session,
    readings: &SyncSender<Reading>,
    has_started: &mut bool,
) -> Result<ControlFlow<()>, Error> {
    loop {
        let next = Instant::now() + INTERVAL;
        let samples = match session.players()? {
            State::Closed => return Ok(ControlFlow::Continue(())),
            // The local player gets id 0, so only a capture with them can be the first.
            State::Playing(samples) if *has_started || samples[0].is_local => Arc::new(samples),
            _ => {
                show("looking for you in the sandbox gamemode or Mouse Fishing");
                if let Some(news) = session.hook() {
                    show("");
                    eprintln!("{news}");
                }
                sleep(SEARCH_INTERVAL);
                continue;
            }
        };
        *has_started = true;
        let reading = Reading {
            time: unix_time(),
            samples: Arc::clone(&samples),
            facts: session.facts(&samples),
        };
        if readings.send(reading).is_err() {
            return Ok(ControlFlow::Break(()));
        }
        while let Some(left) = next.checked_duration_since(Instant::now()) {
            session.wait(&samples, left.min(LISTEN_INTERVAL));
            session.listen(&samples);
        }
    }
}

/// Writes a recording of everything that is read, and shows how it is going.
fn write(readings: Receiver<Reading>) -> Result<(), Error> {
    let mut recording = None;
    let mut shown = 0;
    for Reading {
        time,
        samples,
        facts,
    } in readings
    {
        for broken in &facts.broken {
            show("");
            eprintln!("{broken}");
        }
        let recording = match &mut recording {
            Some(recording) => recording,
            None => recording.insert(create(time)?),
        };
        recording.add(time, &samples, &facts)?;
        let second = time.since_epoch().as_secs();
        if second != shown {
            shown = second;
            show(&recording.status(time, samples.len()));
        }
    }
    Ok(())
}

/// Shows a status in place of the last one.
fn show(status: &str) {
    let mut terminal = io::stderr();
    if terminal.is_terminal() {
        // A terminal that was closed is no reason to stop recording.
        let _ = write!(terminal, "\r\x1b[K{status}");
    }
}

/// Creates the folder and the empty files of a recording.
fn create(started: UnixTime) -> io::Result<Tape<File>> {
    let folder = Path::new(RECORDINGS).join(started.since_epoch().as_secs().to_string());
    fs::create_dir_all(&folder)?;
    let tape = Tape::new(started, |name| {
        let file = File::create_new(folder.join(name))?;
        // The viewer doesn't delete a recording as long as its captures are locked.
        file.lock()?;
        Ok(file)
    })?;
    show("");
    eprintln!("recording to {}, stop with Ctrl+C", folder.display());
    Ok(tape)
}
