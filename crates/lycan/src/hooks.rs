//! Loads the hooks into the game, and finds what they tell.

use std::env;
use std::io::ErrorKind;
use std::path::Path;
use std::process::{Command, Stdio};

use mat::{Addr, Map, Process};

use crate::game::find;

/// Is the command that loads the hooks.
const COMMAND: &str = "clrhook";
/// Is the file with the hooks, which lies next to this program.
const LIBRARY: &str = "liblycan_hooks.so";
/// Is where the hooks put their events, with a number that changes with the layout.
const RING: &str = "liblycan_hooks.so!LYCAN_RING_1";
/// Is a class that the game uses from the start, in the code that gets the hooks.
const ENGINE: &str = "Sandbox.Engine!Sandbox.Engine.GlobalContext";

/// Returns where the events are, once the hooks are in the game.
pub(crate) fn ring(sbox: &Process, map: &Map) -> Option<Addr> {
    find(sbox, map, RING).ok()
}

/// Returns whether the game has the code that gets the hooks.
pub(crate) fn can_load(sbox: &Process, map: &Map) -> bool {
    find(sbox, map, ENGINE).is_ok()
}

/// Loads the hooks into the game, and returns what there is to say about it.
///
/// They stay there until the game closes, and work for all programs that look for them.
pub(crate) fn load(sbox: &Process) -> String {
    let library = match env::current_exe() {
        Ok(program) => program.with_file_name(LIBRARY),
        Err(e) => return format!("can't find the hooks, so short events can get lost: {e}"),
    };
    if !library.exists() {
        return missing(&library);
    }
    let result = Command::new(COMMAND)
        .arg("attach")
        .arg(sbox.pid().to_string())
        .arg(library)
        .stdin(Stdio::null())
        .output();
    let output = match result {
        Ok(output) => output,
        Err(e) if e.kind() == ErrorKind::NotFound => {
            return format!(
                "without the command {COMMAND} there are no hooks, so short events can get lost"
            );
        }
        Err(e) => return format!("can't load the hooks, so short events can get lost: {e}"),
    };
    let said = String::from_utf8_lossy(&output.stderr);
    let said = said.trim();
    if !output.status.success() {
        return format!("can't load the hooks, so short events can get lost: {said}");
    }
    let news = "loaded the hooks, which tell everything from the next time that you join a server";
    match said.is_empty() {
        true => news.to_owned(),
        false => format!("{news}\n{said}"),
    }
}

/// Says how to get the library, because `cargo run` does not build it.
fn missing(library: &Path) -> String {
    format!(
        "without {} there are no hooks, so short events can get lost, but `cargo build` with the same profile makes it for the next start",
        library.display()
    )
}
