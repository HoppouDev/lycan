//! Checks that dialogs work with the mouse.

mod desk;

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use lycan_window::{Action, Do, MainWindow, Offer, Show};
use slint::platform::{PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, ModelRc, PhysicalSize, VecModel};

use self::desk::Desk;

/// Is the middle of the button that deletes the first of three recordings, in a window of this size.
const DELETE: LogicalPosition = LogicalPosition::new(990.0, 420.0);
const SIZE: PhysicalSize = PhysicalSize::new(1600, 900);
/// Is longer than it takes until a tooltip shows.
const TOOLTIP: Duration = Duration::from_secs(2);

fn wait(desk: &Desk, time: Duration) {
    let end = desk.clock.get() + time;
    while desk.clock.get() < end {
        desk.clock.set(desk.clock.get() + Duration::from_millis(20));
        slint::platform::update_timers_and_animations();
    }
}

#[test]
fn a_button_with_a_tooltip_can_be_clicked() {
    let desk = Desk::open();
    let main = MainWindow::new().unwrap();
    desk.window.set_size(SIZE);
    let asked = Rc::new(RefCell::new(Vec::new()));
    let (shared, weak) = (Rc::clone(&asked), main.as_weak());
    main.global::<Do>().on_act(move |action, value| {
        shared.borrow_mut().push((action, value));
        if action == Action::AskToDelete {
            weak.unwrap().invoke_ask_to_delete();
        }
    });
    main.show().unwrap();
    let show = main.global::<Show>();
    show.set_has_recording(true);
    show.set_offers(ModelRc::new(VecModel::from(vec![Offer::default(); 3])));
    main.invoke_open_recordings();
    wait(&desk, TOOLTIP);

    let window = main.window();
    let (position, button) = (DELETE, PointerEventButton::Left);
    window.dispatch_event(WindowEvent::PointerMoved { position });
    wait(&desk, TOOLTIP);
    window.dispatch_event(WindowEvent::PointerPressed { position, button });
    wait(&desk, Duration::from_millis(60));
    window.dispatch_event(WindowEvent::PointerReleased { position, button });
    wait(&desk, TOOLTIP);
    assert_eq!(*asked.borrow(), [(Action::AskToDelete, 0)]);
}
