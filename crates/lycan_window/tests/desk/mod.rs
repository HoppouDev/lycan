//! Runs Slint for tests, without a screen.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use slint::PlatformError;
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter};

/// Has a window that nobody sees, and a clock that only the test moves.
#[derive(Clone)]
pub(crate) struct Desk {
    pub(crate) window: Rc<MinimalSoftwareWindow>,
    pub(crate) clock: Rc<Cell<Duration>>,
}

impl Desk {
    /// Lets Slint use a new desk in this thread, which every test has for itself.
    pub(crate) fn open() -> Self {
        let desk = Desk {
            window: MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer),
            clock: Rc::default(),
        };
        slint::platform::set_platform(Box::new(desk.clone()))
            .expect("the thread should have no other desk");
        desk
    }
}

impl Platform for Desk {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(Rc::<MinimalSoftwareWindow>::clone(&self.window))
    }

    fn duration_since_start(&self) -> Duration {
        self.clock.get()
    }
}
