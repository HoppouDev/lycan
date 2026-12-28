//! Hears which keys are pressed and held.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use bevy::math::Vec2;
use lycan_window::MainWindow;
use slint::ComponentHandle;
use slint::winit_030::winit::event::{ElementState, WindowEvent};
use slint::winit_030::winit::keyboard::PhysicalKey;
use slint::winit_030::{EventResult, WinitWindowAccessor};

use super::desk::Desk;
use super::keys;
use super::keys::{Held, Wish};
use crate::camera::Drive;
use crate::people::Selection;

/// Is what the keyboard holds.
#[derive(Debug, Default)]
pub(super) struct HeldKeys {
    /// Says whether `Shift` is held.
    is_fast: Cell<bool>,
    /// Is the key that was pressed last, while it is held.
    key: Cell<Option<PhysicalKey>>,
    driving: RefCell<Driving>,
}

impl HeldKeys {
    /// Returns where the held keys move the view.
    pub(super) fn drive(&self) -> Drive {
        Drive {
            way: self.driving.borrow().way(),
            is_fast: self.is_fast.get(),
        }
    }
}

/// Has the held keys that move the view, with where each of them goes.
#[derive(Debug, Default)]
struct Driving(Vec<(PhysicalKey, Vec2)>);

impl Driving {
    fn press(&mut self, key: PhysicalKey, way: Vec2) {
        self.release(key);
        self.0.push((key, way));
    }

    /// Lets go of a key, and returns whether it moved the view.
    fn release(&mut self, key: PhysicalKey) -> bool {
        let count = self.0.len();
        self.0.retain(|(other, _)| *other != key);
        self.0.len() < count
    }

    fn release_all(&mut self) {
        self.0.clear();
    }

    fn has(&self, key: PhysicalKey) -> bool {
        self.0.iter().any(|(other, _)| *other == key)
    }

    /// Returns where all keys together go, which is nowhere for opposite ones.
    fn way(&self) -> Vec2 {
        self.0.iter().map(|(_, way)| way).sum()
    }
}

impl Desk {
    /// Notes which keys are held, before Slint tells what they write.
    ///
    /// Slint only tells about released keys where the focus is, which may have moved meanwhile.
    fn listen(&self, event: &WindowEvent) {
        let mut driving = self.held.driving.borrow_mut();
        match event {
            WindowEvent::KeyboardInput { event, .. } => {
                let key = event.physical_key;
                if event.state == ElementState::Pressed {
                    self.held.key.set(Some(key));
                    return;
                }
                if self.held.key.get() == Some(key) {
                    self.held.key.set(None);
                }
                if driving.release(key) {
                    self.stir();
                }
            }
            // Nobody tells when a key is released in another window.
            WindowEvent::Focused(false) => {
                self.held.key.set(None);
                driving.release_all();
                if self.pointer.is_held() {
                    self.release(Selection::Replace);
                }
            }
            WindowEvent::ModifiersChanged(held) => self.held.is_fast.set(held.state().shift_key()),
            // The map only goes on with the focus.
            WindowEvent::Focused(true) => self.stir(),
            _ => {}
        }
    }

    /// Does what a key does, and returns whether it does anything.
    fn press(&self, text: &str, held: Held, is_repeated: bool) -> bool {
        let Some(wish) = keys::find(text, held, self.single_keys()) else {
            return false;
        };
        let Wish(action, value) = wish;
        let key = self.held.key.get();
        // A held arrow would do something else once `Ctrl` is released.
        let drives = key.is_some_and(|key| self.held.driving.borrow().has(key));
        match (keys::way(wish), key) {
            _ if is_repeated && drives => {}
            (Some(way), Some(key)) if !is_repeated => {
                self.held.driving.borrow_mut().press(key, way);
                self.stir();
            }
            (Some(_), _) => {}
            _ if !is_repeated || keys::repeats(action) => self.act(action, value),
            _ => {}
        }
        true
    }
}

/// Lets the desk know about keys and the focus.
pub(super) fn listen(window: &MainWindow, desk: &Rc<Desk>) {
    let shared = Rc::clone(desk);
    window.on_typed(move |text, control, shift, alt, is_repeated| {
        !alt && shared.press(&text, Held { control, shift }, is_repeated)
    });
    let desk = Rc::downgrade(desk);
    window.window().on_winit_window_event(move |_, event| {
        if let Some(desk) = desk.upgrade() {
            desk.listen(event);
        }
        EventResult::Propagate
    });
}

#[cfg(test)]
mod tests {
    use slint::winit_030::winit::keyboard::KeyCode;

    use super::*;

    #[test]
    fn the_view_moves_until_all_keys_are_released() {
        let [ahead, right, back] =
            [KeyCode::KeyW, KeyCode::KeyD, KeyCode::KeyS].map(PhysicalKey::Code);
        let mut driving = Driving::default();
        driving.press(ahead, Vec2::Y);
        driving.press(right, Vec2::X);
        // Pressing a key again doesn't make it faster.
        driving.press(ahead, Vec2::Y);
        assert_eq!(driving.way(), Vec2::ONE);
        assert!(driving.release(right));
        assert!(!driving.release(right));
        assert_eq!(driving.way(), Vec2::Y);
        driving.press(back, Vec2::NEG_Y);
        assert_eq!(driving.way(), Vec2::ZERO);
        driving.release_all();
        assert!(!driving.has(ahead));
    }
}
