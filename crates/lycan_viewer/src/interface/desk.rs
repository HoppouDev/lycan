//! Has what callbacks of the window share, and does what is about the window.

use std::cell::RefCell;
use std::rc::Rc;

use bevy::prelude::Message;
use lycan::recorder::control::Control;
use lycan_window::{Action, Do, MainWindow, Note, Show};
use slint::{CloseRequestResponse, ComponentHandle, SharedString, Weak};

use super::frames::Frames;
use super::keys;
use super::keys::{SingleKeys, Wish};
use super::mouse::Pointer;
use super::parts::people::Search;
use super::scale::Scale;
use super::typing::HeldKeys;
use crate::objects::Edit;
use crate::opening::Open;
use crate::recording::Offer;
use crate::stage::Stage;
use crate::status::Status;
use crate::workshop::Source;

/// Is what callbacks of the window share.
pub(super) struct Desk {
    pub(super) window: Weak<MainWindow>,
    pub(super) stage: RefCell<Stage>,
    pub(super) frames: Frames,
    pub(super) pointer: Pointer,
    pub(super) held: HeldKeys,
    pub(super) scale: Scale,
    pub(super) recorder: RefCell<Control>,
    /// Has the recordings in the order of their list.
    pub(super) offers: RefCell<Vec<Offer>>,
}

impl Desk {
    pub(super) fn new(window: &MainWindow, stage: Stage) -> Self {
        Desk {
            window: window.as_weak(),
            stage: RefCell::new(stage),
            frames: Frames::default(),
            pointer: Pointer::default(),
            held: HeldKeys::default(),
            scale: Scale::default(),
            recorder: RefCell::default(),
            offers: RefCell::default(),
        }
    }

    /// Returns whether keys without `Ctrl` do anything.
    pub(super) fn single_keys(&self) -> SingleKeys {
        single_keys(&self.window)
    }

    /// Asks for a new frame, in which the world goes on.
    pub(super) fn stir(&self) {
        self.frames.is_stale.set(true);
        if let Some(window) = self.window.upgrade() {
            window.window().request_redraw();
        }
    }

    /// Hands something on to the world.
    pub(super) fn tell(&self, message: impl Message) {
        self.stage.borrow_mut().world().write_message(message);
        self.stir();
    }

    /// Tells the user something.
    pub(super) fn say(&self, status: Status) {
        self.stage.borrow_mut().world().insert_resource(status);
        self.stir();
    }

    /// Does what is about the window, and hands everything else on to the world.
    pub(super) fn act(&self, action: Action, value: i32) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let show = window.global::<Show>();
        let is_painting = show.get_note() == Note::Painting;
        let is_open = show.get_has_recording();
        // Whoever uses something else is done with the search.
        if window.get_is_searching() && !matches!(action, Action::Walk | Action::Hover) {
            window.invoke_focus_view();
        }
        // These close a card or turn off a button that may have the focus, and then no key would arrive any more.
        if matches!(
            action,
            Action::Hide | Action::Leave | Action::Clear | Action::Live | Action::ResetObject
        ) {
            window.invoke_focus_view();
        }
        match action {
            Action::Search if is_open => window.invoke_start_search(),
            Action::Hide if is_open => self.hide(&window),
            Action::List if is_open => window.invoke_toggle_list(),
            Action::ShowPictures => self.show_pictures(),
            Action::Appearance if is_open => {
                window.set_has_cards(true);
                window.set_has_list(false);
                window.set_has_appearance(!window.get_has_appearance());
            }
            Action::Pictures if is_open && !is_painting => self.open_pictures(&window),
            Action::Search | Action::Hide | Action::List => {}
            Action::Appearance | Action::Pictures => {}
            Action::Help => window.invoke_open_help(),
            Action::Recordings => self.open_recordings(&window, None),
            Action::Open => self.open(value),
            Action::Live if show.get_has_game() => self.tell(Wish(Action::KeepUp, 0)),
            Action::Live => self.tell(Open(Source::Live)),
            Action::Record if show.get_is_recording() => window.invoke_ask_to_stop(),
            Action::Record => self.start_recording(),
            Action::StopRecording => self.stop_recording(),
            Action::AskToDelete => self.ask_to_delete(&window, value),
            Action::Delete => self.delete(&window, value),
            Action::LargerText | Action::SmallerText | Action::NormalText => {
                self.change_text(action);
            }
            // The switch changed the setting already.
            Action::SingleKeys => {}
            Action::Quit if is_painting && value == 0 => window.invoke_ask_to_quit(),
            // The window can only fail to hide when it is already gone.
            Action::Quit => drop(window.hide()),
            Action::Leave if !window.get_has_cards() => window.set_has_cards(true),
            Action::Leave if window.get_has_appearance() => window.set_has_appearance(false),
            Action::Leave if window.get_is_covered() => window.set_has_list(false),
            // The last row of a screen is the first one of the next.
            Action::WalkPages => {
                let page = (window.get_visible_rows() - 1).max(1);
                self.tell(Wish(Action::Walk, value * page));
            }
            _ => self.tell(Wish(action, value)),
        }
    }

    /// Hides the cards and tells how they come back, or shows them again.
    fn hide(&self, window: &MainWindow) {
        let hides = window.get_has_cards();
        window.set_has_cards(!hides);
        let mut stage = self.stage.borrow_mut();
        let mut status = stage.world().resource_mut::<Status>();
        // Anything else that is there matters more.
        if matches!(*status, Status::Idle | Status::Hint(_)) {
            *status = match hides {
                true => Status::Hint("Press H to show the cards again".to_owned()),
                false => Status::Idle,
            };
        }
        drop(stage);
        self.stir();
    }
}

fn single_keys(window: &Weak<MainWindow>) -> SingleKeys {
    let window = window.upgrade();
    match window.is_none_or(|window| window.global::<Show>().get_has_single_keys()) {
        true => SingleKeys::On,
        false => SingleKeys::Off,
    }
}

/// Lets keys and buttons do something.
pub(super) fn listen(window: &MainWindow, desk: &Rc<Desk>) {
    let shared = Rc::clone(desk);
    window
        .global::<Do>()
        .on_act(move |action, value| shared.act(action, value));
    let weak = window.as_weak();
    window
        .global::<Do>()
        .on_key(move |action, value| keys::name(action, value, single_keys(&weak)).into());
    let shared = Rc::clone(desk);
    let change = move |object, field, text: SharedString, steps| {
        if let Some(edit) = Edit::read(object, field, &text, steps) {
            shared.tell(edit);
        }
    };
    window.global::<Do>().on_change(change);
    let shared = Rc::clone(desk);
    window.on_searched(move |text| shared.tell(Search(text.into())));
    let shared = Rc::clone(desk);
    window.on_woken(move || shared.stir());
    let shared = Rc::clone(desk);
    window.window().on_close_requested(move || {
        shared.act(Action::Quit, 0);
        CloseRequestResponse::KeepWindowShown
    });
}
