//! Starts the viewer.

#![forbid(unsafe_code)]

use std::process::ExitCode;

use lycan::recorder::background;

fn main() -> ExitCode {
    match lycan_viewer::run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{}{e}", background::ERROR);
            ExitCode::FAILURE
        }
    }
}
