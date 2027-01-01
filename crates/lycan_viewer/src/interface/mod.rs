//! Connects the window that Slint shows with the world that Bevy draws.

mod actions;
mod desk;
mod frames;
mod keys;
mod mouse;
pub(crate) mod parts;
mod pictures;
mod recorder;
mod recordings;
mod scale;
mod typing;

use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use lycan_window::{MainWindow, Show};
use slint::{
    ComponentHandle, LogicalSize, PlatformError, RenderingState, SetRenderingNotifierError, Timer,
    TimerMode,
};

use self::desk::Desk;
pub(crate) use self::mouse::Ear;
use crate::opening::Worry;
use crate::picture::Saved;
use crate::saved::{self, Memory, Window};
use crate::settings::Settings;
use crate::stage::Stage;
use crate::wake::Wake;

/// Is the time between two looks at the recorder.
const LOOK: Duration = Duration::from_secs(1);

/// Is why there can't be a window.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Has no screen, or one that Slint can't use.
    #[error(transparent)]
    Window(#[from] PlatformError),
    /// Has a window that can't show the 3D view.
    #[error("{0}")]
    View(SetRenderingNotifierError),
}

/// Is the window with everything in it.
pub(crate) struct Interface {
    window: MainWindow,
    desk: Rc<Desk>,
}

impl Interface {
    /// Creates the window for a world.
    pub(crate) fn new(mut stage: Stage, ear: &Ear) -> Result<Self, Error> {
        let window = MainWindow::new()?;
        let waker = window.as_weak();
        stage.world().insert_resource(Wake(Arc::new(move || {
            // The window may be closed by now, and then nothing has to wake up.
            let _ = waker.upgrade_in_event_loop(|window| window.invoke_woken());
        })));
        actions::add(stage.app());
        parts::add(stage.app(), &window);
        let desk = Rc::new(Desk::new(&window, stage));
        ear.listen_for(&desk);
        mouse::listen(&window, &desk);
        typing::listen(&window, &desk);
        desk::listen(&window, &desk);
        let shared = Rc::clone(&desk);
        window
            .window()
            .set_rendering_notifier(move |state, _| {
                if matches!(state, RenderingState::BeforeRendering) {
                    shared.refresh();
                }
            })
            .map_err(Error::View)?;
        Ok(Interface { window, desk })
    }

    /// Makes everything look as it did at the end of the last time.
    pub(crate) fn recall(&self, memory: &Memory) {
        let window = self.window.window();
        let last = &memory.window;
        window.set_size(LogicalSize::new(last.width, last.height));
        window.set_maximized(last.is_maximized);
        let show = self.window.global::<Show>();
        show.set_has_single_keys(last.has_single_keys);
        self.window.set_keeps_list(last.has_list);
        let mut stage = self.desk.stage.borrow_mut();
        memory.restore(&mut stage.world().resource_mut::<Settings>());
    }

    /// Returns what the next start has to know.
    pub(crate) fn memory(&self) -> Memory {
        let window = self.window.window();
        let size = window.size().to_logical(self.desk.scale.screen.get());
        let mut stage = self.desk.stage.borrow_mut();
        let settings = stage.world().resource::<Settings>();
        let window = Window {
            width: size.width,
            height: size.height,
            is_maximized: window.is_maximized(),
            text: settings.text,
            has_single_keys: self.window.global::<Show>().get_has_single_keys(),
            has_list: self.window.get_keeps_list(),
        };
        Memory::new(window, settings)
    }

    /// Tells the user that the settings of the last time can't be used.
    pub(crate) fn complain(&self, error: &saved::Error) {
        let mut stage = self.desk.stage.borrow_mut();
        stage.world().insert_resource(Worry(Some(format!(
            "Can't read your settings in config.hcl, so they are the defaults until you correct it: {error}"
        ))));
    }

    /// Shows the window until it is closed.
    pub(crate) fn run(&self) -> Result<(), Error> {
        let desk = Rc::clone(&self.desk);
        desk.look_after_recorder();
        let timer = Timer::default();
        timer.start(TimerMode::Repeated, LOOK, move || {
            desk.look_after_recorder();
        });
        let result = self.window.run();
        let mut stage = self.desk.stage.borrow_mut();
        stage.world().resource_mut::<Saved>().wait();
        Ok(result?)
    }
}
