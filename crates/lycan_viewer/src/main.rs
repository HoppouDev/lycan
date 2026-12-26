//! Shows the running game and recordings of it in 3D, with people who move and voxels for the time
//! that they spent somewhere.
//!
//! Started with the folder of a recording, it opens that one.
//! Without it, it shows the running game, or else the newest recording in `positions`.
//! Started with `record`, it has no window and only records.

#![forbid(unsafe_code)]
#![expect(
    clippy::needless_pass_by_value,
    clippy::too_many_arguments,
    clippy::type_complexity,
    reason = "Bevy gives systems everything they use as a parameter, by value"
)]

mod act;
mod camera;
mod colors;
mod diary;
mod interface;
mod keys;
mod live;
mod now;
mod parts;
mod people;
mod picture;
mod playback;
mod recording;
mod render;
mod saved;
mod settings;
mod stage;
mod status;
mod steps;
#[cfg(test)]
mod tests;
mod text;
mod viewer;
mod volume;
mod words;

use std::env;
use std::error::Error;
use std::ffi::OsStr;
use std::path::PathBuf;
use std::process::ExitCode;

use lycan::{background, recorder};

use crate::interface::Interface;
use crate::saved::Store;
use crate::stage::Stage;
use crate::viewer::first;
use crate::volume::Source;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{}{e}", background::ERROR);
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), Box<dyn Error>> {
    let argument = env::args_os().nth(1);
    if argument.as_deref() == Some(OsStr::new(background::RECORD)) {
        return recorder::record();
    }
    let source = argument.map(|folder| Source::Folder(PathBuf::from(folder), None));
    let stage = Stage::new(source.or_else(first));
    slint::BackendSelector::new()
        .require_wgpu_30(stage.graphics())
        .select()?;
    let interface = Interface::new(stage)?;
    let mut store = Store::open();
    interface.recall(&store.read());
    interface.run()?;
    store.write(interface.memory());
    Ok(())
}
