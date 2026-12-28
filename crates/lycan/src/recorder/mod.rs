//! Records where every player is, for many hours if need be.
//!
//! [`lycan_recording::format`] describes the files.

pub mod background;
pub mod control;

mod tape;

use std::error::Error;
use std::fs::{self, File};
use std::io::{self, IsTerminal, Write};
use std::path::Path;
use std::thread::sleep;
use std::time::Duration;

use lycan_recording::UnixTime;
use lycan_recording::format::{CAPTURES, MAPS, NAMES, RECORDINGS};

use self::tape::Tape;
use crate::clock::unix_time;
use crate::session::{Moment, SEARCH_INTERVAL, Session};

/// Follows running players closely, while 8 hours with 60 players stay below 700 MB.
const INTERVAL: Duration = Duration::from_millis(50);

/// Records every player until the program is stopped, also when the game closes and starts again.
///
/// # Errors
///
/// Fails when the recording can't be written, the game can't be read or an update changed its layout.
pub fn record() -> Result<(), Box<dyn Error>> {
    let mut recording = None;
    loop {
        match Session::find() {
            Err(e @ mat::Error::Denied { .. }) => return Err(e.into()),
            Err(e) => show(&format!("waiting for the game: {e}")),
            Ok(session) => follow(session, &mut recording).inspect_err(|_| show(""))?,
        }
        sleep(SEARCH_INTERVAL);
    }
}

/// Records the players in a running game until it closes.
fn follow(mut session: Session, recording: &mut Option<Tape<File>>) -> Result<(), Box<dyn Error>> {
    let mut shown = 0;
    loop {
        let samples = match session.players()? {
            Moment::Closed => return Ok(()),
            // The local player gets id 0, so only a capture with them can be the first.
            Moment::Playing(samples) if recording.is_some() || samples[0].is_local => samples,
            _ => {
                show("looking for you in the sandbox gamemode or Mouse Fishing");
                sleep(SEARCH_INTERVAL);
                continue;
            }
        };
        let time = unix_time();
        let recording = match recording {
            Some(recording) => recording,
            None => recording.insert(create(time)?),
        };
        recording.add(time, &samples)?;
        let second = time.since_epoch().as_secs();
        if second != shown {
            shown = second;
            show(&recording.status(time, samples.len()));
        }
        sleep(INTERVAL);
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
    let create = |name| File::create_new(folder.join(name));
    let files = [create(CAPTURES)?, create(NAMES)?, create(MAPS)?];
    // The viewer doesn't delete a recording as long as this is locked.
    files[0].lock()?;
    show("");
    eprintln!("recording to {}, stop with Ctrl+C", folder.display());
    Ok(Tape::new(started, files))
}
