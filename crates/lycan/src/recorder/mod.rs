//! Records where every player is and what they do, for many hours if need be.
//!
//! [`lycan_recording::format`] describes the files.

pub mod background;
pub mod control;

mod log;
mod tape;

use std::fs::{self, File};
use std::io::{self, IsTerminal, Write};
use std::path::Path;
use std::thread::sleep;
use std::time::Instant;

use lycan_recording::UnixTime;
use lycan_recording::format::RECORDINGS;
use thiserror::Error;

use self::tape::Tape;
use crate::clock::unix_time;
use crate::ids;
use crate::session::{INTERVAL, LISTEN_INTERVAL, SEARCH_INTERVAL, Session, State};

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
    let mut recording = None;
    loop {
        match Session::find() {
            Err(e @ mat::Error::Denied { .. }) => return Err(Error::Game(e.into())),
            Err(e) => show(&format!("waiting for the game: {e}")),
            Ok(session) => follow(session, &mut recording).inspect_err(|_| show(""))?,
        }
        sleep(SEARCH_INTERVAL);
    }
}

/// Records the players in a running game until it closes.
fn follow(mut session: Session, recording: &mut Option<Tape<File>>) -> Result<(), Error> {
    let mut shown = 0;
    loop {
        let next = Instant::now() + INTERVAL;
        let samples = match session.players()? {
            State::Closed => return Ok(()),
            // The local player gets id 0, so only a capture with them can be the first.
            State::Playing(samples) if recording.is_some() || samples[0].is_local => samples,
            _ => {
                show("looking for you in the sandbox gamemode or Mouse Fishing");
                sleep(SEARCH_INTERVAL);
                continue;
            }
        };
        let time = unix_time();
        let facts = session.facts(&samples);
        for broken in &facts.broken {
            show("");
            eprintln!("{broken}");
        }
        let recording = match recording {
            Some(recording) => recording,
            None => recording.insert(create(time)?),
        };
        recording.add(time, &samples, &facts.list)?;
        let second = time.since_epoch().as_secs();
        if second != shown {
            shown = second;
            show(&recording.status(time, samples.len()));
        }
        while let Some(left) = next.checked_duration_since(Instant::now()) {
            sleep(left.min(LISTEN_INTERVAL));
            session.listen(&samples);
        }
    }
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
