//! Keeps track of the recorder that runs next to the viewer.

use std::mem;
use std::process::Child;
use std::thread::sleep;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::background::{self, Progress, Recorder};

/// Is how long a recorder may take to stop, although it normally takes a few milliseconds.
const STOPPING: Duration = Duration::from_secs(1);
/// Is the time between two looks at whether it stopped.
const LOOK: Duration = Duration::from_millis(10);

/// Tells whether something is recorded.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum State {
    /// Means that nothing is recorded.
    #[default]
    Off,
    /// Means that the recorder runs, but had nothing to record yet.
    Waiting,
    /// Has a recording that grows.
    Running(Progress),
    /// Has a recording that was stopped from here.
    Saved(Progress),
    /// Has a recording that stopped without being told to from here, and nobody knows why.
    Ended(Progress),
    /// Means that something went wrong, although a part may have been saved before.
    Failed {
        /// Says what went wrong.
        reason: String,
        /// Is what was recorded until then.
        saved: Option<Progress>,
    },
}

impl State {
    fn failed(reason: String) -> Self {
        State::Failed {
            reason,
            saved: None,
        }
    }
}

/// Finds, starts and stops recorders.
#[derive(Debug, Default)]
pub struct Control {
    state: State,
    recorder: Option<Recorder>,
    /// Is the recorder if this program started it, which then has to collect it.
    child: Option<Child>,
    /// Is when this program started the recorder.
    started: Option<SystemTime>,
}

impl Control {
    /// Tells what the recorder does.
    pub fn state(&self) -> &State {
        &self.state
    }

    /// Returns whether a recorder runs.
    pub fn is_active(&self) -> bool {
        self.recorder.is_some()
    }

    /// Looks at the recorder again, and returns whether it ended by itself.
    pub fn update(&mut self) -> bool {
        self.collect();
        if self.recorder.is_none() {
            self.recorder = Recorder::find();
        }
        let Some(recorder) = &mut self.recorder else {
            return false;
        };
        let progress = recorder.progress();
        if recorder.is_running() {
            self.state = progress.map_or(State::Waiting, State::Running);
            return false;
        }
        self.recorder = None;
        let saved = match mem::take(&mut self.state) {
            State::Running(progress) => Some(progress),
            State::Failed { saved, .. } => saved,
            _ => None,
        };
        // A viewer that was opened later only knows when the recording began.
        let began = saved
            .as_ref()
            .map(|saved| UNIX_EPOCH + saved.started.since_epoch());
        let reason = self.started.take().or(began).and_then(background::failure);
        self.state = match (reason, saved) {
            (Some(reason), saved) => State::Failed { reason, saved },
            (None, Some(saved)) => State::Ended(saved),
            (None, None) => {
                State::failed("the recorder ended before it recorded anything".to_owned())
            }
        };
        true
    }

    /// Starts a recorder, unless there is one.
    pub fn start(&mut self) {
        if self.is_active() {
            return;
        }
        self.started = Some(SystemTime::now());
        match background::start() {
            Ok(child) => {
                self.recorder = Some(Recorder::of(&child));
                self.child = Some(child);
                self.state = State::Waiting;
            }
            Err(e) => self.state = State::failed(e.to_string()),
        }
    }

    /// Stops the recorder and waits for its last capture.
    pub fn stop(&mut self) {
        let Some(recorder) = &mut self.recorder else {
            return;
        };
        if let Err(e) = recorder.stop() {
            self.state = State::failed(format!("the recorder can't be stopped: {e}"));
            return;
        }
        for _ in 0..STOPPING.as_millis() / LOOK.as_millis() {
            if !recorder.is_running() {
                break;
            }
            sleep(LOOK);
        }
        if recorder.is_running() {
            // It stops as soon as it can, and until then `update` keeps looking at it.
            self.state = State::Failed {
                reason: "the recorder does not answer yet".to_owned(),
                saved: recorder.progress(),
            };
            return;
        }
        if let State::Running(last) = &self.state {
            // The folder is known by now, so this works without the process.
            self.state = State::Saved(recorder.progress().unwrap_or_else(|| last.clone()));
        } else {
            self.state = State::Off;
        }
        self.recorder = None;
        self.started = None;
    }

    /// Frees the number of the recorder that was started here once it ended.
    fn collect(&mut self) {
        // Waiting for it could take forever, so this is tried with each update instead.
        if let Some(child) = &mut self.child
            && !matches!(child.try_wait(), Ok(None))
        {
            self.child = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use super::*;

    #[test]
    fn a_recorder_that_fails_at_once_is_told() {
        let mut child = Command::new("true").spawn().unwrap();
        child.wait().unwrap();
        let mut control = Control {
            state: State::Waiting,
            recorder: Some(Recorder::of(&child)),
            child: Some(child),
            started: Some(SystemTime::now()),
        };
        assert!(control.update());
        assert!(matches!(control.state, State::Failed { .. }));
        assert!(!control.is_active());
    }
}
