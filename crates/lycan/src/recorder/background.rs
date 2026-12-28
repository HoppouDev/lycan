//! Runs recorders as processes of their own, so that a recording outlives the viewer.

use std::fs::{self, File};
use std::io;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use lycan_recording::UnixTime;
use lycan_recording::format::{CAPTURES, RECORDINGS};
use thiserror::Error;

/// Is the argument that makes this program a recorder.
pub const RECORD: &str = "record";
/// Starts the line that tells why this program failed.
pub const ERROR: &str = "error: ";

/// Is the program that records, which tells recorders apart from others.
const PROGRAM: &str = "lycan_viewer";
/// Keeps the program even after a new build replaced its file.
const THIS_PROGRAM: &str = "/proc/self/exe";
/// Has what recorders without a terminal would print.
const LOG: &str = "recorder.log";

/// Tells why a recorder can't be stopped.
#[derive(Debug, Error)]
pub(crate) enum StopError {
    #[error(transparent)]
    Kill(#[from] io::Error),
    /// Has what the system says, such as that the process belongs to someone else.
    #[error("{0}")]
    Refused(String),
}

/// Is a running recorder, no matter who started it.
#[derive(Debug)]
pub(crate) struct Recorder {
    pid: u32,
    /// Is missing until the first capture.
    folder: Option<PathBuf>,
}

/// Tells how a recording is going, from what is really on the disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Progress {
    /// Is the folder of the recording.
    pub folder: PathBuf,
    /// Is when it began.
    pub started: UnixTime,
    /// Is what all of its files take, in bytes.
    pub size: u64,
    /// Is how long ago the last capture was written.
    idle: Duration,
}

impl Progress {
    /// Returns the time from the first to the last capture.
    pub fn length(&self) -> Duration {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        now.saturating_sub(self.started.since_epoch() + self.idle)
    }
}

/// Starts a recorder that keeps running when this program or its terminal closes.
///
/// # Errors
///
/// Fails when the folder for recordings can't be written or no process can be started.
pub(crate) fn start() -> io::Result<Child> {
    fs::create_dir_all(RECORDINGS)?;
    let log = File::create(Path::new(RECORDINGS).join(LOG))?;
    Command::new(THIS_PROGRAM)
        .arg0(PROGRAM)
        .arg(RECORD)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(log)
        // A terminal only takes its own process group with it.
        .process_group(0)
        .spawn()
}

/// Returns why a recorder that ran at the time `since` failed, if [`start`] started it.
pub(crate) fn failure(since: SystemTime) -> Option<String> {
    let path = Path::new(RECORDINGS).join(LOG);
    // An older reason belongs to an earlier recorder.
    path.metadata()
        .and_then(|log| log.modified())
        .ok()
        .filter(|written| *written >= since)?;
    let log = fs::read_to_string(path).ok()?;
    let reason = log
        .lines()
        .rev()
        .find_map(|line| line.strip_prefix(ERROR))?;
    Some(reason.to_owned())
}

impl Recorder {
    /// Finds a running recorder, and the latest one when there are several.
    pub(crate) fn find() -> Option<Self> {
        let processes = fs::read_dir("/proc").ok()?.flatten();
        let pids = processes.filter_map(|entry| entry.file_name().to_str()?.parse().ok());
        let pid = pids.filter(|pid| is_recorder(*pid)).max()?;
        Some(Recorder { pid, folder: None })
    }

    /// Returns the recorder that [`start`] started, which may have failed already.
    pub(crate) fn of(child: &Child) -> Self {
        Recorder {
            pid: child.id(),
            folder: None,
        }
    }

    /// Returns whether it still records.
    pub(crate) fn is_running(&self) -> bool {
        is_recorder(self.pid)
    }

    /// Returns the progress, or nothing before the first capture.
    pub(crate) fn progress(&mut self) -> Option<Progress> {
        if self.folder.is_none() {
            self.folder = recorded_folder(self.pid);
        }
        let folder = self.folder.clone()?;
        let started = folder.file_name()?.to_str()?.parse().ok()?;
        let file = folder.join(CAPTURES).metadata().ok()?;
        let written = file.modified().ok()?;
        let files = fs::read_dir(&folder).ok()?.flatten();
        let sizes = files.filter_map(|file| Some(file.metadata().ok()?.len()));
        Some(Progress {
            folder,
            started: Duration::from_secs(started).into(),
            size: sizes.sum(),
            idle: SystemTime::now()
                .duration_since(written)
                .unwrap_or_default(),
        })
    }

    /// Stops the recorder, which is safe at any time because it writes only whole captures.
    ///
    /// # Errors
    ///
    /// Fails when the process belongs to someone else.
    pub(crate) fn stop(&self) -> Result<(), StopError> {
        // By now the number could belong to another program.
        if !self.is_running() {
            return Ok(());
        }
        let output = Command::new("kill").arg(self.pid.to_string()).output()?;
        match output.status.success() {
            true => Ok(()),
            false => {
                let reason = String::from_utf8_lossy(&output.stderr);
                Err(StopError::Refused(reason.trim().to_owned()))
            }
        }
    }
}

/// Returns whether the process `pid` is a recorder that has not exited.
fn is_recorder(pid: u32) -> bool {
    // An exited process has no arguments any more.
    fs::read(format!("/proc/{pid}/cmdline")).is_ok_and(|arguments| is_record_command(&arguments))
}

fn is_record_command(arguments: &[u8]) -> bool {
    let mut arguments = arguments.split(|byte| *byte == 0);
    let program = arguments
        .next()
        .and_then(|a| a.rsplit(|byte| *byte == b'/').next());
    program == Some(PROGRAM.as_bytes()) && arguments.next() == Some(RECORD.as_bytes())
}

/// Returns the folder of the recording that the process `pid` writes.
fn recorded_folder(pid: u32) -> Option<PathBuf> {
    let files = fs::read_dir(format!("/proc/{pid}/fd")).ok()?.flatten();
    let mut paths = files.filter_map(|file| fs::read_link(file.path()).ok());
    let captures = paths.find(|path| path.ends_with(CAPTURES))?;
    captures.parent().map(Path::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_recorders_are_recognized() {
        let command = |arguments: &str| is_record_command(arguments.as_bytes());
        assert!(command("target/release/lycan_viewer\0record\0"));
        assert!(command("lycan_viewer\0record\0"));
        assert!(!command("lycan_viewer\0positions/1\0"));
        assert!(!command("vim\0record\0"));
        assert!(!command("vim\0lycan_viewer\0record\0"));
        assert!(!command(""));
    }

    #[test]
    fn the_size_counts_every_file() {
        let root = std::env::temp_dir().join(format!("lycan-size-{}", std::process::id()));
        let folder = root.join("7");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(CAPTURES), [0; 40]).unwrap();
        fs::write(folder.join("texts.txt"), "bait\n").unwrap();
        let mut recorder = Recorder {
            pid: std::process::id(),
            folder: Some(folder),
        };
        let progress = recorder.progress();
        fs::remove_dir_all(&root).unwrap();
        let progress = progress.unwrap();
        assert_eq!(progress.size, 45);
        assert_eq!(progress.started, UnixTime::from_millis(7000));
    }

    #[test]
    fn the_folder_is_found_through_the_open_file() {
        let folder = std::env::temp_dir().join(format!("lycan-test-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let file = File::create(folder.join(CAPTURES)).unwrap();
        let found = recorded_folder(std::process::id());
        drop(file);
        fs::remove_dir_all(&folder).unwrap();
        assert_eq!(found, Some(folder));
    }
}
