//! Shows the running game and recordings of it in 3D.
//!
//! People move, and voxels stand for the time that they spent somewhere.
//! Started with the file of a recording, it opens that one.
//! Without it, it shows the running game, or else the newest recording.
//! Started with `record`, it has no window and only records.

#![forbid(unsafe_code)]
#![expect(
    clippy::needless_pass_by_value,
    clippy::type_complexity,
    reason = "Bevy gives systems everything they use as a parameter, by value"
)]

mod camera;
mod clock;
mod figures;
mod interface;
mod map;
mod objects;
mod opening;
mod people;
mod picture;
mod playback;
mod recording;
mod saved;
pub mod scene;
mod settings;
mod stage;
mod status;
#[cfg(test)]
mod tests;
mod text;
mod view;
mod viewer;
mod voxels;
mod wake;
mod weather;
mod workshop;

use std::env;
use std::ffi::OsStr;
use std::path::PathBuf;

use lycan::recorder::{self, background};

use crate::interface::{Ear, Interface};
use crate::recording::MapChoice;
use crate::saved::{Memory, Store};
use crate::stage::Stage;
use crate::viewer::{ViewerPlugin, first};
use crate::workshop::Source;

/// Is why the program can't run.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Can't record.
    #[error(transparent)]
    Recorder(#[from] recorder::Error),
    /// Can't open the window.
    #[error(transparent)]
    Interface(#[from] interface::Error),
    /// Can't save the settings.
    #[error("can't save the settings: {0}")]
    Settings(#[from] saved::Error),
}

/// Runs the program with the arguments from the command line until its window closes.
///
/// # Errors
///
/// Fails when recording, or opening the window, is not possible.
pub fn run() -> Result<(), Error> {
    let argument = env::args_os().nth(1);
    if argument.as_deref() == Some(OsStr::new(background::RECORD)) {
        return Ok(recorder::record()?);
    }
    let source = argument.map(|path| Source::File(PathBuf::from(path), MapChoice::Longest));
    let stage = Stage::new(ViewerPlugin {
        source: source.or_else(first),
    });
    let ear = Ear::default();
    slint::BackendSelector::new()
        .require_wgpu_30(stage.graphics())
        .with_winit_custom_application_handler(ear.clone())
        .select()
        .map_err(interface::Error::from)?;
    let interface = Interface::new(stage, &ear)?;
    let mut store = Store::open();
    let memory = store.read().unwrap_or_else(|e| {
        interface.complain(&e);
        Memory::default()
    });
    interface.recall(&memory);
    interface.run()?;
    Ok(store.write(&interface.memory())?)
}
