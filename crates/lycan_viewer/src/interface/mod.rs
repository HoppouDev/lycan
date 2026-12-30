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
use crate::picture::Saved;
use crate::saved::{Frame, Memory};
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
        window.set_size(LogicalSize::new(memory.width, memory.height));
        window.set_maximized(memory.is_maximized);
        let show = self.window.global::<Show>();
        show.set_has_single_keys(memory.has_single_keys);
        self.window.set_keeps_list(memory.has_list);
        let mut stage = self.desk.stage.borrow_mut();
        memory.restore(&mut stage.world().resource_mut::<Settings>());
    }

    /// Returns what the next start has to know.
    pub(crate) fn memory(&self) -> Memory {
        let window = self.window.window();
        let size = window.size().to_logical(self.desk.scale.screen.get());
        let mut stage = self.desk.stage.borrow_mut();
        let frame = Frame {
            width: size.width,
            height: size.height,
            is_maximized: window.is_maximized(),
            has_single_keys: self.window.global::<Show>().get_has_single_keys(),
            has_list: self.window.get_keeps_list(),
        };
        Memory::new(frame, stage.world().resource::<Settings>())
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
