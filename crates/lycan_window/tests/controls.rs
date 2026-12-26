//! Checks what this copy of the Material library does differently, above all the ripples.
//!
//! They look as [Google's] do.
//!
//! [Google's]: https://github.com/material-components/material-web/blob/main/ripple/internal/ripple.ts

#![expect(
    clippy::unwrap_used,
    reason = "a test ends when its window doesn't open"
)]

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Key, Platform, PointerEventButton, WindowAdapter, WindowEvent};
use slint::{
    ComponentHandle, LogicalPosition, PhysicalSize, PlatformError, Rgb8Pixel, SharedString,
};

use controls::{Controls, Settings, Shape};

/// Has windows with controls to press.
mod controls {
    slint::slint! {
        #[edition = "1.19"]
        import { Slider, StateLayerArea, Switch } from "../ui/material/material.slint";

        export enum Shape { wide, tall }

        export component Controls inherits Window {
            in property <Shape> shape;
            background: black;

            StateLayerArea {
                x: 0;
                y: 0;
                width: root.shape == Shape.wide ? 300px : 40px;
                height: root.shape == Shape.wide ? 40px : 300px;
                color: white;
            }
        }

        export component Settings inherits Window {
            in-out property <float> value <=> slider.value;
            in-out property <bool> checked <=> switch.checked;
            callback slid <=> slider.value-changed;
            callback switched <=> switch.checked-state-changed;

            slider := Slider {
                x: 0;
                y: 0;
                width: 300px;
                enabled: true;
                minimum: 1;
                maximum: 6;
                stop-count: 5;
            }

            switch := Switch {
                x: 0;
                y: 100px;
                width: 52px;
                height: 32px;
            }
        }
    }
}

/// Is how long each step of the clock takes, which is one frame at 100 frames per second.
const STEP: Duration = Duration::from_millis(10);

/// Is the side of the window, which has room for both shapes.
const SIDE: u32 = 300;

/// Runs Slint with a clock that only the test moves.
struct Desk {
    window: Rc<MinimalSoftwareWindow>,
    clock: Rc<Cell<Duration>>,
}

impl Platform for Desk {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(Rc::<MinimalSoftwareWindow>::clone(&self.window))
    }

    fn duration_since_start(&self) -> Duration {
        self.clock.get()
    }
}

/// Is someone who presses controls and looks at them.
struct Person<T> {
    controls: T,
    window: Rc<MinimalSoftwareWindow>,
    clock: Rc<Cell<Duration>>,
    pixels: Vec<Rgb8Pixel>,
}

impl Person<Controls> {
    fn new(shape: Shape) -> Self {
        let mut person = Person::open(Controls::new);
        person.controls.set_shape(shape);
        person.wait(STEP);
        person
    }
}

impl<T: ComponentHandle> Person<T> {
    fn open(controls: impl FnOnce() -> Result<T, PlatformError>) -> Self {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        let clock = Rc::new(Cell::new(Duration::ZERO));
        let desk = Desk {
            window: Rc::clone(&window),
            clock: Rc::clone(&clock),
        };
        slint::platform::set_platform(Box::new(desk)).unwrap();
        let controls = controls().unwrap();
        window.set_size(PhysicalSize::new(SIDE, SIDE));
        controls.show().unwrap();
        let mut person = Self {
            controls,
            window,
            clock,
            pixels: vec![Rgb8Pixel::default(); (SIDE * SIDE) as usize],
        };
        person.wait(STEP);
        person
    }

    /// Lets time pass, and returns whether the last frame of it drew anything.
    fn wait(&mut self, time: Duration) -> bool {
        let end = self.clock.get() + time;
        let mut is_drawn = false;
        while self.clock.get() < end {
            self.clock.set(self.clock.get() + STEP);
            slint::platform::update_timers_and_animations();
            is_drawn = self.window.draw_if_needed(|renderer| {
                renderer.render(&mut self.pixels, SIDE as usize);
            });
        }
        is_drawn
    }

    /// Clicks for 50 ms and takes the pointer away, so that only the ripple lights the control.
    fn click(&mut self, x: f32, y: f32) {
        let (position, button) = (LogicalPosition::new(x, y), PointerEventButton::Left);
        self.window
            .dispatch_event(WindowEvent::PointerPressed { position, button });
        self.wait(Duration::from_millis(50));
        self.window
            .dispatch_event(WindowEvent::PointerReleased { position, button });
        self.window.dispatch_event(WindowEvent::PointerExited);
        self.wait(STEP);
    }

    fn press_key(&self, text: impl Into<SharedString>) {
        self.window
            .dispatch_event(WindowEvent::KeyPressed { text: text.into() });
    }

    fn release_key(&self, text: impl Into<SharedString>) {
        self.window
            .dispatch_event(WindowEvent::KeyReleased { text: text.into() });
    }

    /// Returns how bright the control is at a place.
    fn light(&self, x: usize, y: usize) -> u8 {
        self.pixels[y * SIDE as usize + x].r
    }

    /// Returns how bright the control is at the darkest of its corners.
    fn darkest_corner(&self, shape: Shape) -> u8 {
        let (right, bottom) = if shape == Shape::Wide {
            (299, 39)
        } else {
            (39, 299)
        };
        [(0, 0), (right, 0), (0, bottom), (right, bottom)]
            .map(|(x, y)| self.light(x, y))
            .into_iter()
            .min()
            .unwrap()
    }
}

fn a_click_spreads_everywhere_and_fades(shape: Shape) {
    let mut person = Person::new(shape);
    let (far_x, far_y) = if shape == Shape::Wide {
        (290, 20)
    } else {
        (20, 290)
    };

    person.click(10.0, 10.0);
    assert!(person.light(10, 10) > 0, "it starts where the pointer is");
    person.wait(Duration::from_millis(150));
    assert!(person.light(10, 10) > 0, "it stays after letting go");
    assert!(person.light(far_x, far_y) > 0, "it spreads");
    person.wait(Duration::from_millis(250));
    assert!(person.darkest_corner(shape) > 0, "it reaches every corner");
    person.wait(Duration::from_millis(375));
    assert!(
        person.pixels.iter().all(|pixel| pixel.r == 0),
        "it fades out"
    );
    assert!(!person.wait(STEP * 10), "nothing is drawn afterwards");
}

#[test]
fn a_click_spreads_over_a_wide_control_and_fades() {
    a_click_spreads_everywhere_and_fades(Shape::Wide);
}

#[test]
fn a_click_spreads_over_a_tall_control_and_fades() {
    a_click_spreads_everywhere_and_fades(Shape::Tall);
}

#[test]
fn a_ripple_starts_small_and_soft() {
    let mut person = Person::new(Shape::Wide);
    let position = LogicalPosition::new(60.0, 20.0);
    let button = PointerEventButton::Left;
    person
        .window
        .dispatch_event(WindowEvent::PointerMoved { position });
    person.wait(Duration::from_secs(1));
    let hovered = person.light(60, 20);

    person
        .window
        .dispatch_event(WindowEvent::PointerPressed { position, button });
    person.wait(STEP * 3);
    let line: Vec<_> = (60..300).map(|x| person.light(x, 20)).collect();
    assert!(line[0] > hovered, "it is brighter than the pointer alone");
    assert_eq!(
        line[239], hovered,
        "the rest of the control doesn't light up"
    );
    let steps = line.windows(2).map(|pair| pair[0].abs_diff(pair[1]));
    assert!(steps.max().unwrap() <= 2, "it has no hard edge");
}

#[test]
fn a_ripple_stays_until_the_pointer_lets_go() {
    let mut person = Person::new(Shape::Wide);
    let position = LogicalPosition::new(60.0, 20.0);
    let button = PointerEventButton::Left;
    person
        .window
        .dispatch_event(WindowEvent::PointerPressed { position, button });
    person.wait(Duration::from_secs(3));
    let held = person.light(60, 20);

    person
        .window
        .dispatch_event(WindowEvent::PointerReleased { position, button });
    person.wait(Duration::from_secs(1));
    assert!(held > person.light(60, 20));
}

#[test]
fn a_key_starts_the_ripple_in_the_middle() {
    let mut person = Person::new(Shape::Wide);
    // The last click must not decide where the key's ripple starts.
    person.click(10.0, 10.0);
    person.wait(Duration::from_secs(1));
    person.press_key(Key::Tab);
    person.release_key(Key::Tab);
    person.wait(Duration::from_secs(1));
    let focused = person.light(60, 20);

    person.press_key(" ");
    person.wait(STEP * 3);
    assert!(person.light(150, 20) > focused);
    assert_eq!(person.light(5, 20), focused);
    assert_eq!(person.light(294, 20), focused);
    person.release_key(" ");
    person.wait(Duration::from_secs(1));
    assert_eq!(person.light(150, 20), focused);
    assert!(!person.wait(STEP * 10), "nothing is drawn afterwards");
}

#[test]
fn clicking_again_starts_another_ripple() {
    let mut person = Person::new(Shape::Wide);
    person.click(10.0, 20.0);
    person.wait(Duration::from_millis(450));
    let old = person.light(290, 20);

    person.click(290.0, 20.0);
    assert!(
        person.light(290, 20) > old,
        "the new ripple is at the new place"
    );
    assert_eq!(person.light(5, 20), 0, "the old ripple is gone");
}

#[test]
fn losing_the_focus_ends_the_press_of_a_key() {
    let mut person = Person::new(Shape::Wide);
    person.press_key(Key::Tab);
    person.release_key(Key::Tab);
    person.press_key(" ");
    person.wait(STEP * 3);
    // The key opened another window, so its release never arrives here.
    person
        .window
        .dispatch_event(WindowEvent::WindowActiveChanged(false));
    person.wait(Duration::from_secs(1));
    assert_eq!(person.light(150, 20), 0, "the ripple is gone");

    person
        .window
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    person.wait(Duration::from_secs(1));
    let focused = person.light(150, 20);
    person.press_key(" ");
    person.wait(STEP * 3);
    assert!(person.light(150, 20) > focused, "the key works again");
}

#[test]
fn a_slider_counts_from_its_least_value() {
    let mut person = Person::open(Settings::new);
    person.click(120.0, 22.0);
    assert_eq!(person.controls.get_value(), 3.0);
    person.click(299.0, 22.0);
    assert_eq!(person.controls.get_value(), 6.0);
}

#[test]
fn only_the_user_causes_callbacks() {
    let mut person = Person::open(Settings::new);
    let calls = Rc::new(Cell::new(0));
    let slid = Rc::clone(&calls);
    person.controls.on_slid(move |_| slid.set(slid.get() + 1));
    let switched = Rc::clone(&calls);
    person
        .controls
        .on_switched(move |_| switched.set(switched.get() + 1));
    person.controls.set_value(4.0);
    person.controls.set_checked(true);
    person.wait(STEP * 3);
    assert_eq!(calls.get(), 0);

    person.click(120.0, 22.0);
    assert_eq!(calls.get(), 1);
    person.click(26.0, 116.0);
    assert_eq!(calls.get(), 2);
    assert!(!person.controls.get_checked());
}
