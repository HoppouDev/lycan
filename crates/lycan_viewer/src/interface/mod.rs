//! Connects the window that Slint shows with the world that Bevy draws.

mod actions;
mod keys;
pub(crate) mod parts;

use std::cell::{Cell, RefCell};
use std::error::Error;
use std::rc::{self, Rc};
use std::sync::Arc;
use std::time::{Duration, Instant};

use bevy::math::{Rect, UVec2, Vec2, vec2};
use bevy::prelude::Message;
use lycan::recorder::control::{Control, State};
use lycan_window::{Action, Do, MainWindow, Note, Offer as Shown, Show};
use slint::platform::WindowEvent;
use slint::winit_030::winit::event::{
    DeviceEvent, DeviceId, ElementState, WindowEvent as WinitEvent,
};
use slint::winit_030::winit::event_loop::ActiveEventLoop;
use slint::winit_030::winit::keyboard::PhysicalKey;
use slint::winit_030::winit::window::CursorGrabMode;
use slint::winit_030::{CustomApplicationHandler, EventResult, WinitWindowAccessor};
use slint::{
    CloseRequestResponse, ComponentHandle, LogicalSize, RenderingState, SharedString, Timer,
    TimerMode, Weak,
};

use self::actions::{PICTURES, next};
use self::keys::{Driving, Held, Wish};
use self::parts::marks;
use self::parts::marks::Mouse;
use self::parts::people::Search;
use self::parts::{attach, model};
use crate::camera::{Drive, Motion, Pilot, Room, SLIP, Touch};
use crate::opening::{Open, close};
use crate::people::Selection;
use crate::picture::{Saved, show_folder};
use crate::playback::Playback;
use crate::recording::{MapChoice, Offer, Opened, offers, throw_away};
use crate::saved::Memory;
use crate::settings::{PictureSize, Settings};
use crate::stage::Stage;
use crate::status::Status;
use crate::text::{clock, date, long};
use crate::wake::Wake;
use crate::workshop::Source;

/// Are the text sizes that can be set, as factors.
const SIZES: [f32; 7] = [0.8, 1.0, 1.2, 1.4, 1.6, 1.8, 2.0];

/// Is the longest time between two looks at where people are.
///
/// While the program should be calm, it is also the shortest one between two pictures.
const FRAME: Duration = Duration::from_millis(33);
/// Is the time between two looks at the recorder.
const LOOK: Duration = Duration::from_secs(1);

/// Is the window with everything in it.
pub(crate) struct Interface {
    pub(crate) window: MainWindow,
    desk: Rc<Desk>,
}

/// Is what callbacks of the window share.
struct Desk {
    window: Weak<MainWindow>,
    stage: RefCell<Stage>,
    /// Is set when something may look different, so that the world has to go on.
    is_stale: Cell<bool>,
    /// Is where the mouse is on the view.
    mouse: Cell<Option<Vec2>>,
    /// Is where a button was pressed on the view, while it is held.
    pressed: Cell<Option<Vec2>>,
    /// Is set while the mouse looks around, for which the window hides and holds it.
    is_held: Cell<bool>,
    /// Says whether `Shift` is held.
    is_fast: Cell<bool>,
    /// Is the key that was pressed last, while it is held.
    key: Cell<Option<PhysicalKey>>,
    driving: RefCell<Driving>,
    /// Is the number of the mark below the mouse.
    mark: Cell<Option<usize>>,
    /// Has the recordings in the order of their list.
    offers: RefCell<Vec<Offer>>,
    recorder: RefCell<Control>,
    /// Lets the world go on when the next picture has time.
    next: Timer,
    /// Is set when the world already drew the picture for the next frame of the window.
    is_ahead: Cell<bool>,
    /// Is how many real pixels are as long as one of Slint's, as the screen wants it.
    screen: Cell<f32>,
    /// Is the same with the text size of the user.
    scale: Cell<f32>,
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
            && desk.is_held.get()
        {
            desk.tell(Touch::Turn(vec2(x as f32, y as f32)));
        }
        EventResult::Propagate
    }
}

impl Desk {
    /// Asks for a new frame, in which the world goes on.
    fn stir(&self) {
        self.is_stale.set(true);
        if let Some(window) = self.window.upgrade() {
            window.window().request_redraw();
        }
    }

    /// Notes which keys are held, before Slint tells what they write.
    ///
    /// Slint only tells about released keys where the focus is, which may have moved meanwhile.
    fn listen(&self, event: &WinitEvent) {
        let mut driving = self.driving.borrow_mut();
        match event {
            WinitEvent::KeyboardInput { event, .. } => {
                let key = event.physical_key;
                if event.state == ElementState::Pressed {
                    self.key.set(Some(key));
                    return;
                }
                if self.key.get() == Some(key) {
                    self.key.set(None);
                }
                if driving.release(key) {
                    self.stir();
                }
            }
            // Nobody tells when a key is released in another window.
            WinitEvent::Focused(false) => {
                self.key.set(None);
                driving.release_all();
                if self.is_held.get() {
                    self.release(Selection::Replace);
                }
            }
            WinitEvent::ModifiersChanged(held) => self.is_fast.set(held.state().shift_key()),
            // The map only goes on with the focus.
            WinitEvent::Focused(true) => self.stir(),
            _ => {}
        }
    }

    /// Hands something on to the world.
    fn tell(&self, message: impl Message) {
        self.stage.borrow_mut().world().write_message(message);
        self.stir();
    }

    /// Does what is about the window, and hands everything else on to the world.
    fn act(&self, action: Action, value: i32) {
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
        // These close a card whose button may have the focus, and then no key would arrive any more.
        if matches!(
            action,
            Action::Hide | Action::Leave | Action::Clear | Action::Live
        ) {
            window.invoke_focus_view();
        }
        match action {
            Action::Search if is_open => window.invoke_start_search(),
            Action::Hide if is_open => self.hide(&window),
            Action::ShowPictures => self.show_pictures(),
            Action::Appearance if is_open => {
                window.set_has_cards(true);
                window.set_has_list(false);
                window.set_has_appearance(!window.get_has_appearance());
            }
            Action::Pictures if is_open && !is_painting => self.open_pictures(&window),
            Action::Search | Action::Hide | Action::Appearance | Action::Pictures => {}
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
            Action::Leave if window.get_has_list() => window.set_has_list(false),
            // The last row of a screen is the first one of the next.
            Action::WalkPages => {
                let page = (window.get_visible_rows() - 1).max(1);
                self.tell(Wish(Action::Walk, value * page));
            }
            _ => self.tell(Wish(action, value)),
        }
    }

    /// Lets the user choose the size of a picture.
    fn open_pictures(&self, window: &MainWindow) {
        let size = window.window().size();
        let sizes = PICTURES.map(|picture| {
            let pixels = picture.pixels(UVec2::new(size.width, size.height));
            let name = match picture {
                PictureSize::View => "Like the view",
                PictureSize::Uhd => "4K",
                PictureSize::Uhd2 => "8K",
            };
            SharedString::from(format!("{name}, {} \u{d7} {}", pixels.x, pixels.y))
        });
        window.global::<Show>().set_picture_sizes(model(sizes));
        window.invoke_open_pictures();
    }

    /// Lists all recordings. `opening` is one that is about to be shown.
    fn open_recordings(&self, window: &MainWindow, opening: Option<&Offer>) {
        let offers = offers();
        let mut stage = self.stage.borrow_mut();
        let opened = stage.world().get_resource::<Opened>();
        let shown = offers.iter().map(|offer| {
            let [begin, end] = offer.times;
            let length = long(end.since(begin));
            Shown {
                title: date(begin, "%-d %B %Y, %H:%M").into(),
                details: format!("{}, {length}", offer.map_name).into(),
                is_open: match opening {
                    Some(opening) => opening == offer,
                    None => opened.is_some_and(|opened| {
                        opened.folder.file_name() == offer.folder.file_name()
                            && offer.map == MapChoice::One(opened.map)
                    }),
                },
            }
        });
        window.global::<Show>().set_offers(model(shown));
        drop(stage);
        self.offers.replace(offers);
        window.invoke_open_recordings();
    }

    /// Opens a recording from the list.
    fn open(&self, index: i32) {
        let offers = self.offers.borrow();
        if let Some(offer) = offers.get(index as usize) {
            self.tell(Open(Source::Folder(offer.folder.clone(), offer.map)));
        }
    }

    /// Tells the user something.
    fn say(&self, status: Status) {
        self.stage.borrow_mut().world().insert_resource(status);
        self.stir();
    }

    fn start_recording(&self) {
        let mut recorder = self.recorder.borrow_mut();
        recorder.start();
        if let State::Failed { reason, .. } = recorder.state() {
            self.say(Status::Problem(format!("Can't record: {reason}")));
        }
        drop(recorder);
        self.show_recorder();
    }

    fn stop_recording(&self) {
        let mut recorder = self.recorder.borrow_mut();
        recorder.stop();
        match recorder.state() {
            State::Saved(progress) => {
                let folder = progress.folder.display();
                self.say(Status::Done(format!("Saved the recording to {folder}")));
            }
            State::Failed { reason, .. } => {
                self.say(Status::Problem(format!(
                    "Still recording, because {reason}"
                )));
            }
            _ => {}
        }
        drop(recorder);
        self.show_recorder();
    }

    /// Looks whether the recorder still runs, which also works for one that was started elsewhere.
    fn look_after_recorder(&self) {
        let mut recorder = self.recorder.borrow_mut();
        if recorder.update() {
            let why = match recorder.state() {
                State::Failed { reason, .. } => format!("Recording failed: {reason}"),
                _ => "The recording ended, but not from here. Press R to start another one".into(),
            };
            self.say(Status::Problem(why));
        }
        drop(recorder);
        self.show_recorder();
    }

    fn show_recorder(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let recorder = self.recorder.borrow();
        let show = window.global::<Show>();
        show.set_is_recording(recorder.is_active());
        show.set_recorder(match recorder.state() {
            State::Running(progress) => format!("Recording {}", clock(progress.length())).into(),
            State::Waiting => "Waiting to record".into(),
            _ => "Record".into(),
        });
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

    /// Shows the folder with the pictures in the file manager.
    fn show_pictures(&self) {
        if let Err(e) = show_folder() {
            let problem = Status::Problem(format!("Can't open the folder with the pictures: {e}"));
            self.stage.borrow_mut().world().insert_resource(problem);
            self.stir();
        }
    }

    /// Asks whether a recording from the list should go away.
    fn ask_to_delete(&self, window: &MainWindow, index: i32) {
        let offers = self.offers.borrow();
        let Some(offer) = offers.get(index as usize) else {
            return;
        };
        let begin = date(offer.times[0], "%-d %B %Y, %H:%M");
        let maps = match offer.is_part {
            true => " with all of its maps",
            false => "",
        };
        let show = window.global::<Show>();
        show.set_question(format!("The recording of {begin}{maps} goes to the trash.").into());
        show.set_asked_offer(index);
        window.invoke_ask_to_delete();
    }

    /// Deletes a recording from the list, and shows what is left.
    fn delete(&self, window: &MainWindow, index: i32) {
        let offer = self.offers.borrow().get(index as usize).cloned();
        let Some(Offer { folder, .. }) = offer else {
            return;
        };
        if let Err(e) = throw_away(&folder) {
            let problem = Status::Problem(format!("Can't delete the recording: {e}"));
            self.stage.borrow_mut().world().insert_resource(problem);
            self.stir();
            return;
        }
        let mut stage = self.stage.borrow_mut();
        let opened = stage.world().get_resource::<Opened>();
        let is_open = opened.is_some_and(|opened| opened.folder.file_name() == folder.file_name());
        let Some(newest) = offers().into_iter().next() else {
            if is_open {
                close(stage.world());
            }
            drop(stage);
            self.stir();
            return;
        };
        drop(stage);
        if is_open {
            let source = Source::Folder(newest.folder.clone(), newest.map);
            self.tell(Open(source));
        }
        // Whoever deletes one often deletes more.
        self.open_recordings(window, is_open.then_some(&newest));
    }

    /// Makes everything larger or smaller.
    fn change_text(&self, action: Action) {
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
    fn fit_text(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let text = self.stage.borrow_mut().world().resource::<Settings>().text;
        let window = window.window();
        let now = window.scale_factor();
        // Only another screen changes this from outside.
        if now != self.scale.get() {
            self.screen.set(now);
        }
        let scale_factor = self.screen.get() * text;
        self.scale.set(scale_factor);
        if scale_factor != now {
            let size = window.size().to_logical(scale_factor);
            window.dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor });
            window.dispatch_event(WindowEvent::Resized { size });
        }
    }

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
        self.is_held.set(is_held == Some(true));
    }

    /// Ends what the mouse does while a button is pressed.
    fn release(&self, selection: Selection) {
        self.pressed.set(None);
        if self.is_held.replace(false)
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
        if self.is_held.get() {
            return;
        }
        self.mouse.set(place);
        let mark = place.and_then(|place| marks::find(&window, place));
        match (self.pressed.get(), place) {
            (Some(start), Some(place)) => {
                self.tell(Touch::Move(place));
                if place.distance(start) > SLIP {
                    self.hold(&window);
                }
            }
            _ if self.mark.replace(mark) != mark => self.stir(),
            _ => {}
        }
    }

    /// Lets the world go on without the window, which only draws again when it looks different.
    fn look_ahead(self: &Rc<Self>) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        // A window that nobody sees doesn't draw, and must not fall behind.
        if self.is_ahead.get() {
            return;
        }
        let begin = Instant::now();
        let mut stage = self.stage.borrow_mut();
        self.note(window.window(), stage.world());
        if stage.update() || stage.has_drawn() {
            self.is_ahead.set(true);
            window.window().request_redraw();
        } else {
            self.plan(&window, &mut stage, begin);
        }
    }

    /// Tells the world whether the window has the focus, and where held keys move the view.
    fn note(&self, window: &slint::Window, world: &mut bevy::prelude::World) {
        let has_focus = window.with_winit_window(|window| window.has_focus());
        let is_calm = world.resource::<Settings>().is_calm && has_focus == Some(false);
        let mut motion = world.resource_mut::<Motion>();
        (motion.is_calm, motion.has_focus) = (is_calm, has_focus == Some(true));
        world.insert_resource(Drive {
            way: self.driving.borrow().way(),
            is_fast: self.is_fast.get(),
        });
    }

    /// Asks for the next frame as soon as it may look different. `begin` is when this one began.
    fn plan(self: &Rc<Self>, window: &MainWindow, stage: &mut Stage, begin: Instant) {
        let window = window.window();
        let is_awake = stage.is_awake();
        let world = stage.world();
        let is_calm = world.resource::<Motion>().is_calm;
        if is_awake && !is_calm {
            window.request_redraw();
            return;
        }
        if !is_awake && !world.resource::<Playback>().is_playing {
            return;
        }
        let next = world.resource::<Motion>().next.filter(|_| !is_calm);
        let wait = next.map_or(FRAME, |next| next.min(FRAME));
        let desk = Rc::downgrade(self);
        let wait = wait.saturating_sub(begin.elapsed());
        self.next.start(TimerMode::SingleShot, wait, move || {
            if let Some(desk) = desk.upgrade() {
                desk.look_ahead();
            }
        });
    }

    /// Brings the picture and everything that is written about it up to date.
    fn refresh(self: &Rc<Self>) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let scale = window.window().scale_factor();
        if scale != self.scale.get() {
            // The size of a window can't change while it is being drawn.
            let desk = Rc::clone(self);
            Timer::single_shot(Duration::ZERO, move || desk.fit_text());
        }
        let mut stage = self.stage.borrow_mut();
        let size = window.window().size();
        let size = UVec2::new(size.width, size.height);
        let mut is_new = stage.resize(size, scale) | self.is_stale.replace(false);
        let room = window.get_room();
        let free = Rect::new(room.left, 0.0, size.x as f32 / scale, room.bottom);
        let world = stage.world();
        if world.resource::<Room>().0 != free {
            world.insert_resource(Room(free));
            is_new = true;
        }
        let is_ahead = self.is_ahead.replace(false);
        if !is_new && !is_ahead && !stage.is_awake() {
            return;
        }
        let begin = Instant::now();
        self.note(window.window(), stage.world());
        let drags = |start: Vec2| self.mouse.get().is_none_or(|at| at.distance(start) > SLIP);
        let is_dragging = self.pressed.get().is_some_and(drags);
        if is_new || !is_ahead {
            stage.world().resource_mut::<Mouse>().0 = self.mouse.get().filter(|_| !is_dragging);
            stage.update();
        }
        self.plan(&window, &mut stage, begin);
        if let Some(picture) = stage.picture() {
            window.set_view(picture);
        }
    }
}

/// Lets the desk know about the focus and held keys.
fn listen_to_window(window: &MainWindow, desk: &Rc<Desk>) {
    let desk = Rc::downgrade(desk);
    window.window().on_winit_window_event(move |_, event| {
        if let Some(desk) = desk.upgrade() {
            desk.listen(event);
        }
        EventResult::Propagate
    });
}

impl Interface {
    /// Creates the window for a world.
    pub(crate) fn new(mut stage: Stage, ear: &Ear) -> Result<Self, Box<dyn Error>> {
        let window = MainWindow::new()?;
        let waker = window.as_weak();
        stage.world().insert_resource(Wake(Arc::new(move || {
            // The window may be closed by now, and then nothing has to wake up.
            let _ = waker.upgrade_in_event_loop(|window| window.invoke_woken());
        })));
        attach(stage.app(), &window);
        let desk = Rc::new(Desk {
            window: window.as_weak(),
            stage: RefCell::new(stage),
            is_stale: Cell::new(true),
            mouse: Cell::default(),
            pressed: Cell::default(),
            is_held: Cell::default(),
            is_fast: Cell::default(),
            key: Cell::default(),
            driving: RefCell::default(),
            mark: Cell::default(),
            offers: RefCell::default(),
            recorder: RefCell::default(),
            next: Timer::default(),
            is_ahead: Cell::default(),
            screen: Cell::new(1.0),
            scale: Cell::default(),
        });
        ear.0.replace(Rc::downgrade(&desk));
        listen_to_mouse(&window, &desk);
        listen_to_window(&window, &desk);
        listen_to_actions(&window, &desk);
        let shared = Rc::clone(&desk);
        window
            .window()
            .set_rendering_notifier(move |state, _| {
                if matches!(state, RenderingState::BeforeRendering) {
                    shared.refresh();
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Interface { window, desk })
    }

    /// Makes everything look as it did at the end of the last time.
    pub(crate) fn recall(&self, memory: &Memory) {
        let window = self.window.window();
        window.set_size(LogicalSize::new(memory.width, memory.height));
        window.set_maximized(memory.is_maximized);
        let show = self.window.global::<Show>();
        show.set_has_single_keys(memory.has_single_keys);
        let mut stage = self.desk.stage.borrow_mut();
        let mut settings = stage.world().resource_mut::<Settings>();
        settings.text = memory.text;
        settings.look = memory.look;
        settings.detail = memory.detail;
        settings.reach = memory.reach;
        settings.least = memory.least;
        settings.has_voxels = memory.has_voxels;
        settings.has_people = memory.has_people;
        settings.has_names = memory.has_names;
        settings.has_trails = memory.has_trails;
        settings.has_map = memory.has_map;
        settings.cuts_trees = memory.cuts_trees;
        settings.is_calm = memory.is_calm;
    }

    /// Returns what the next start has to know.
    pub(crate) fn memory(&self) -> Memory {
        let window = self.window.window();
        let size = window.size().to_logical(self.desk.screen.get());
        let mut stage = self.desk.stage.borrow_mut();
        let settings = stage.world().resource::<Settings>();
        Memory {
            width: size.width,
            height: size.height,
            is_maximized: window.is_maximized(),
            text: settings.text,
            has_single_keys: self.window.global::<Show>().get_has_single_keys(),
            look: settings.look,
            detail: settings.detail,
            reach: settings.reach,
            least: settings.least,
            has_voxels: settings.has_voxels,
            has_people: settings.has_people,
            has_names: settings.has_names,
            has_trails: settings.has_trails,
            has_map: settings.has_map,
            cuts_trees: settings.cuts_trees,
            is_calm: settings.is_calm,
        }
    }

    /// Shows the window until it is closed.
    pub(crate) fn run(&self) -> Result<(), Box<dyn Error>> {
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

/// Lets the mouse move the camera and choose people.
fn listen_to_mouse(window: &MainWindow, desk: &Rc<Desk>) {
    let shared = Rc::clone(desk);
    window.on_pressed(move |x, y, picks| {
        let place = vec2(x, y);
        if let Some(window) = shared.window.upgrade() {
            window.invoke_focus_view();
        }
        shared.pressed.set(Some(place));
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

/// Lets keys and buttons do something.
fn listen_to_actions(window: &MainWindow, desk: &Rc<Desk>) {
    let has_single_keys = |window: &Weak<MainWindow>| {
        let window = window.upgrade();
        window.is_none_or(|window| window.global::<Show>().get_has_single_keys())
    };
    let shared = Rc::clone(desk);
    window
        .global::<Do>()
        .on_act(move |action, value| shared.act(action, value));
    let weak = window.as_weak();
    window
        .global::<Do>()
        .on_key(move |action, value| keys::name(action, value, has_single_keys(&weak)).into());
    let shared = Rc::clone(desk);
    window.on_typed(move |text, control, shift, alt, is_repeated| {
        let held = Held { control, shift };
        let wish = keys::find(&text, held, has_single_keys(&shared.window));
        let Some(wish) = wish.filter(|_| !alt) else {
            return false;
        };
        let Wish(action, value) = wish;
        let key = shared.key.get();
        // A held arrow would do something else once `Ctrl` is released.
        let drives = key.is_some_and(|key| shared.driving.borrow().has(key));
        match (keys::way(wish), key) {
            _ if is_repeated && drives => {}
            (Some(way), Some(key)) if !is_repeated => {
                shared.driving.borrow_mut().press(key, way);
                shared.stir();
            }
            (Some(_), _) => {}
            _ if !is_repeated || keys::repeats(action) => shared.act(action, value),
            _ => {}
        }
        true
    });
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
