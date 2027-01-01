//! Decides when the next frame is drawn, and brings the window up to date for it.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use bevy::math::{Rect, UVec2};
use bevy::prelude::World;
use slint::winit_030::WinitWindowAccessor;
use slint::{ComponentHandle, Timer, TimerMode, Window};

use super::desk::Desk;
use super::parts::marks::Mouse;
use crate::camera::{Motion, Room};
use crate::playback::Playback;
use crate::settings::Settings;
use crate::stage::Stage;

/// Knows what the next frame needs.
pub(super) struct Frames {
    /// Is set when something may look different, so that the world has to go on.
    pub(super) is_stale: Cell<bool>,
    /// Is set when the world already drew the picture for the next frame of the window.
    is_ahead: Cell<bool>,
    /// Lets the world go on when the next picture has time.
    next: Timer,
}

impl Default for Frames {
    fn default() -> Self {
        Frames {
            is_stale: Cell::new(true),
            is_ahead: Cell::default(),
            next: Timer::default(),
        }
    }
}

/// Returns whether the view is drawn with every refresh of the screen.
fn has_full_speed(stage: &mut Stage) -> bool {
    let is_awake = stage.is_awake();
    let motion = stage.world().resource::<Motion>();
    is_awake && !motion.is_calm && !motion.has_beat
}

impl Desk {
    /// Lets the world go on without the window, which only draws again when it looks different.
    fn look_ahead(self: &Rc<Self>) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        // A window that nobody sees doesn't draw, and must not fall behind.
        if self.frames.is_ahead.get() {
            return;
        }
        let begin = Instant::now();
        let mut stage = self.stage.borrow_mut();
        self.frames.is_stale.set(false);
        self.note(window.window(), stage.world());
        if stage.update() || stage.has_drawn() {
            self.frames.is_ahead.set(true);
            window.window().request_redraw();
        } else {
            self.plan(&mut stage, begin);
        }
    }

    /// Tells the world whether it should be calm, where the mouse is and where held keys move the view.
    fn note(&self, window: &Window, world: &mut World) {
        let has_focus = window.with_winit_window(|window| window.has_focus());
        let is_calm = world.resource::<Settings>().is_calm && has_focus == Some(false);
        world.resource_mut::<Motion>().is_calm = is_calm;
        world.insert_resource(self.held.drive());
        world.resource_mut::<Mouse>().0 = self.pointer.hovers();
    }

    /// Asks for the next frame as soon as it may look different. `begin` is when this one began.
    fn plan(self: &Rc<Self>, stage: &mut Stage, begin: Instant) {
        let wait = if has_full_speed(stage) {
            // Work that waits for the screen and then takes longer than a refresh would miss every second one.
            Duration::ZERO
        } else if stage.is_awake() || stage.world().resource::<Playback>().is_playing {
            let wait = stage.world().resource::<Motion>().wait();
            wait.saturating_sub(begin.elapsed())
        } else {
            return;
        };
        let desk = Rc::downgrade(self);
        self.frames
            .next
            .start(TimerMode::SingleShot, wait, move || {
                if let Some(desk) = desk.upgrade() {
                    desk.look_ahead();
                }
            });
    }

    /// Brings the picture and everything that is written about it up to date.
    pub(super) fn refresh(self: &Rc<Self>) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let scale = window.window().scale_factor();
        if scale != self.scale.now.get() {
            // The size of a window can't change while it is being drawn.
            let desk = Rc::clone(self);
            Timer::single_shot(Duration::ZERO, move || desk.fit_text());
        }
        let mut stage = self.stage.borrow_mut();
        let size = window.window().size();
        let size = UVec2::new(size.width, size.height);
        let is_ahead = self.frames.is_ahead.replace(false);
        // At full speed, the next picture is early enough for what happened since this one.
        let has_time = is_ahead && has_full_speed(&mut stage);
        let mut is_new = stage.resize(size, scale);
        is_new |= !has_time && self.frames.is_stale.replace(false);
        let room = window.get_room();
        let free = Rect::new(room.left, 0.0, size.x as f32 / scale, room.bottom);
        let world = stage.world();
        if world.resource::<Room>().0 != free {
            world.insert_resource(Room(free));
            is_new = true;
        }
        if !is_new && !is_ahead && !stage.is_awake() {
            return;
        }
        let begin = Instant::now();
        self.note(window.window(), stage.world());
        if is_new || !is_ahead {
            stage.update();
        }
        self.plan(&mut stage, begin);
        if let Some(picture) = stage.picture() {
            window.set_view(picture);
        }
    }
}
