//! Starts and stops the recorder, and shows what it does.

use lycan::recorder::control::State;
use lycan_window::Show;
use slint::ComponentHandle;

use super::desk::Desk;
use crate::status::Status;
use crate::text::clock;

impl Desk {
    pub(super) fn start_recording(&self) {
        let mut recorder = self.recorder.borrow_mut();
        recorder.start();
        if let State::Failed { reason, .. } = recorder.state() {
            self.say(Status::Problem(format!("Can't record: {reason}")));
        }
        drop(recorder);
        self.show_recorder();
    }

    pub(super) fn stop_recording(&self) {
        let mut recorder = self.recorder.borrow_mut();
        recorder.stop();
        match recorder.state() {
            State::Saved(progress) => {
                let folder = progress.folder.display();
                self.say(Status::Done(format!("Saved the recording to {folder}")));
            }
            State::Failed { reason, .. } => {
                self.say(Status::Problem(format!(
                    "Still recording, because {reason}"
                )));
            }
            _ => {}
        }
        drop(recorder);
        self.show_recorder();
    }

    /// Looks whether the recorder still runs, which also works for one that was started elsewhere.
    pub(super) fn look_after_recorder(&self) {
        let mut recorder = self.recorder.borrow_mut();
        if recorder.update() {
            let why = match recorder.state() {
                State::Failed { reason, .. } => format!("Recording failed: {reason}"),
                _ => "The recording ended, but not from here. Press R to start another one".into(),
            };
            self.say(Status::Problem(why));
        }
        drop(recorder);
        self.show_recorder();
    }

    fn show_recorder(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let recorder = self.recorder.borrow();
        let show = window.global::<Show>();
        show.set_is_recording(recorder.is_active());
        show.set_recorder(match recorder.state() {
            State::Running(progress) => format!("Recording {}", clock(progress.length())).into(),
            State::Waiting => "Waiting to record".into(),
            _ => "Record".into(),
        });
    }
}
