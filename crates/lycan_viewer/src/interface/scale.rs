//! Makes everything in the window as large as the screen and the user want.

use std::cell::Cell;

use lycan_window::Action;
use slint::ComponentHandle;
use slint::platform::WindowEvent;

use super::actions::next;
use super::desk::Desk;
use crate::settings::Settings;

/// Are the text sizes that can be set, as factors.
const SIZES: [f32; 7] = [0.8, 1.0, 1.2, 1.4, 1.6, 1.8, 2.0];

/// Is how many real pixels are as long as one of Slint's.
#[derive(Debug)]
pub(super) struct Scale {
    /// Is what the screen wants.
    pub(super) screen: Cell<f32>,
    /// Is the same with the text size of the user.
    pub(super) now: Cell<f32>,
}

impl Default for Scale {
    fn default() -> Self {
        Scale {
            screen: Cell::new(1.0),
            now: Cell::default(),
        }
    }
}

impl Desk {
    /// Makes everything larger or smaller.
    pub(super) fn change_text(&self, action: Action) {
        let mut stage = self.stage.borrow_mut();
        let text = &mut stage.world().resource_mut::<Settings>().text;
        *text = match action {
            Action::LargerText => next(&SIZES, |size| *size >= *text, 1),
            Action::SmallerText => next(&SIZES, |size| *size >= *text, -1),
            _ => 1.0,
        };
        drop(stage);
        self.fit_text();
    }

    /// Gives everything the size that the screen and the user want.
    pub(super) fn fit_text(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let text = self.stage.borrow_mut().world().resource::<Settings>().text;
        let window = window.window();
        let now = window.scale_factor();
        // Only another screen changes this from outside.
        if now != self.scale.now.get() {
            self.scale.screen.set(now);
        }
        let scale_factor = self.scale.screen.get() * text;
        self.scale.now.set(scale_factor);
        if scale_factor != now {
            let size = window.size().to_logical(scale_factor);
            window.dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor });
            window.dispatch_event(WindowEvent::Resized { size });
        }
    }
}
