//! Lets the mouse move the camera and choose people.

use std::cell::{Cell, RefCell};
use std::rc::{self, Rc};

use bevy::math::{Vec2, vec2};
use lycan_window::MainWindow;
use slint::ComponentHandle;
use slint::winit_030::winit::event::{DeviceEvent, DeviceId};
use slint::winit_030::winit::event_loop::ActiveEventLoop;
use slint::winit_030::winit::window::CursorGrabMode;
use slint::winit_030::{CustomApplicationHandler, EventResult, WinitWindowAccessor};

use super::desk::Desk;
use super::parts::marks;
use crate::camera::{Pilot, SLIP, Touch};
use crate::objects::handles::Handles;
use crate::people::Selection;

/// Is what the mouse does on the view.
#[derive(Debug, Default)]
pub(super) struct Pointer {
    place: Cell<Option<Vec2>>,
    /// Is where a button was pressed, while it is held.
    pressed: Cell<Option<Vec2>>,
    /// Says whether it drags a handle of an object, and not the view.
    has_handle: Cell<bool>,
    /// Is set while the mouse looks around, for which the window hides and holds it.
    is_held: Cell<bool>,
    /// Is the number of the mark below the mouse.
    mark: Cell<Option<usize>>,
}

impl Pointer {
    /// Returns where the mouse is, unless it drags something.
    pub(super) fn hovers(&self) -> Option<Vec2> {
        let drags = |start: Vec2| self.place.get().is_none_or(|at| at.distance(start) > SLIP);
        let is_dragging = self.pressed.get().is_some_and(drags);
        self.place.get().filter(|_| !is_dragging)
    }

    /// Returns whether the window holds the mouse.
    pub(super) fn is_held(&self) -> bool {
        self.is_held.get()
    }
}

/// Hears how the mouse moves while the window holds it, which Slint does not tell.
#[derive(Clone, Default)]
pub(crate) struct Ear(Rc<RefCell<rc::Weak<Desk>>>);

impl CustomApplicationHandler for Ear {
    fn device_event(
        &mut self,
        _: &ActiveEventLoop,
        _: DeviceId,
        event: DeviceEvent,
    ) -> EventResult {
        if let DeviceEvent::MouseMotion { delta: (x, y) } = event
            && let Some(desk) = self.0.borrow().upgrade()
            && desk.pointer.is_held.get()
        {
            desk.tell(Touch::Turn(vec2(x as f32, y as f32)));
        }
        EventResult::Propagate
    }
}

impl Ear {
    /// Tells a desk from now on.
    pub(super) fn listen_for(&self, desk: &Rc<Desk>) {
        self.0.replace(Rc::downgrade(desk));
    }
}

impl Desk {
    /// Holds the mouse, so that no edge of the screen stops it, unless a map moves with it.
    fn hold(&self, window: &MainWindow) {
        let is_flat = self
            .stage
            .borrow_mut()
            .world()
            .resource::<Pilot>()
            .dimensions
            .is_flat();
        if is_flat {
            return;
        }
        let is_held = window.window().with_winit_window(|window| {
            let is_held = window.set_cursor_grab(CursorGrabMode::Locked).is_ok();
            if is_held {
                window.set_cursor_visible(false);
            }
            is_held
        });
        // X11 can't do this, and then the places of the mouse still tell how it moves.
        self.pointer.is_held.set(is_held == Some(true));
    }

    /// Ends what the mouse does while a button is pressed.
    pub(super) fn release(&self, selection: Selection) {
        self.pointer.pressed.set(None);
        if self.pointer.is_held.replace(false)
            && let Some(window) = self.window.upgrade()
        {
            window.window().with_winit_window(|window| {
                // The mouse is free without the focus anyway, so this can't leave it held.
                let _ = window.set_cursor_grab(CursorGrabMode::None);
                window.set_cursor_visible(true);
            });
        }
        self.tell(Touch::Release(selection));
    }

    /// Shows who is below the mouse, or moves the camera with it.
    fn point(&self, place: Option<Vec2>) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        if self.pointer.is_held.get() {
            return;
        }
        self.pointer.place.set(place);
        let mark = place.and_then(|place| marks::find(&window, place));
        match (self.pointer.pressed.get(), place) {
            (Some(start), Some(place)) => {
                self.tell(Touch::Move(place));
                if place.distance(start) > SLIP && !self.pointer.has_handle.get() {
                    self.hold(&window);
                }
            }
            _ if self.pointer.mark.replace(mark) != mark => self.stir(),
            _ => {}
        }
    }
}

/// Lets the mouse move the camera and choose people.
pub(super) fn listen(window: &MainWindow, desk: &Rc<Desk>) {
    let shared = Rc::clone(desk);
    window.on_pressed(move |x, y, picks| {
        let place = vec2(x, y);
        if let Some(window) = shared.window.upgrade() {
            window.invoke_focus_view();
        }
        shared.pointer.pressed.set(Some(place));
        let mut stage = shared.stage.borrow_mut();
        let handle = stage.world().resource::<Handles>().at(place);
        drop(stage);
        shared.pointer.has_handle.set(handle.is_some());
        shared.tell(Touch::Press { place, picks });
    });
    let shared = Rc::clone(desk);
    window.on_moved(move |x, y| shared.point(Some(vec2(x, y))));
    let shared = Rc::clone(desk);
    window.on_left(move || shared.point(None));
    let shared = Rc::clone(desk);
    window.on_released(move |adds| {
        shared.release(match adds {
            true => Selection::Toggle,
            false => Selection::Replace,
        });
    });
    let shared = Rc::clone(desk);
    window.on_scrolled(move |x, y, by| {
        let place = vec2(x, y);
        shared.tell(Touch::Scroll { place, by });
    });
    let shared = Rc::clone(desk);
    window.on_clicked_again(move |x, y| shared.tell(Touch::Again(vec2(x, y))));
}
