//! Checks that everything works with the keyboard alone.

#![expect(
    clippy::unwrap_used,
    reason = "a test ends when its window doesn't open"
)]

mod desk;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use lycan_window::{Action, Do, Event, Field, Friend, MainWindow, Note, Object, Person, Row, Show};
use slint::platform::{Key, WindowEvent};
use slint::{ComponentHandle, ModelRc, PhysicalSize, SharedString, VecModel};

use self::desk::Desk;

/// Is long enough for cards to slide away.
const SLIDE: Duration = Duration::from_millis(400);
/// Is more than how many controls the window has.
const CONTROLS: usize = 40;

/// Are buttons of the card about a person, some of which go away when they are used.
const PERSON: [Action; 5] = [
    Action::GoThere,
    Action::Follow,
    Action::Eyes,
    Action::Toggle,
    Action::Clear,
];

/// Are buttons of the list of objects and of the card about one.
const OBJECT: [Action; 5] = [
    Action::Clear,
    Action::ShowObject,
    Action::ShowCollider,
    Action::SwitchCollision,
    Action::ResetObject,
];

/// Is a number that was asked for, with its object, what was typed and how many steps to go on.
type Change = (i32, Field, String, i32);

/// Is someone who only has a keyboard.
struct Typist {
    main: MainWindow,
    clock: Rc<Cell<Duration>>,
    /// Has the keys that nothing else used.
    typed: Rc<RefCell<Vec<SharedString>>>,
    asked: Rc<RefCell<Vec<(Action, i32)>>>,
}

impl Typist {
    fn new(width: u32) -> Self {
        let Desk { window, clock } = Desk::open();
        let main = MainWindow::new().unwrap();
        window.set_size(PhysicalSize::new(width, 900));
        let typed = Rc::new(RefCell::new(Vec::new()));
        let shared = Rc::clone(&typed);
        main.on_typed(move |text, _, _, _, _| {
            // The viewer leaves everything to Slint that has no meaning, above all `Tab`.
            let is_known = text == "f";
            if is_known {
                shared.borrow_mut().push(text);
            }
            is_known
        });
        let asked = Rc::new(RefCell::new(Vec::new()));
        let (shared, weak) = (Rc::clone(&asked), main.as_weak());
        main.global::<Do>().on_act(move |action, value| {
            shared.borrow_mut().push((action, value));
            answer(&weak.unwrap(), action);
        });
        main.show().unwrap();
        let typist = Typist {
            main,
            clock,
            typed,
            asked,
        };
        typist.reset();
        typist
    }

    /// Shows a recording, someone with a friend, and a message.
    fn reset(&self) {
        let show = self.main.global::<Show>();
        show.set_has_recording(true);
        show.set_title("Recording".into());
        show.set_here("2 here".into());
        show.set_has_person(true);
        show.set_person(Person::default());
        show.set_friends(list([Friend::default()]));
        show.set_events(list([Event::default(), Event::default(), Event::default()]));
        show.set_next_event(1);
        show.set_note(Note::Jumped);
        self.main.set_has_cards(true);
        self.main.set_has_settings(false);
        self.main.set_has_list(false);
        self.main.set_keeps_list(true);
        self.main.set_tab(0);
        self.main.invoke_clear_search();
        self.main.invoke_focus_view();
        self.wait(SLIDE);
        self.typed.borrow_mut().clear();
        self.asked.borrow_mut().clear();
    }

    fn wait(&self, time: Duration) {
        let end = self.clock.get() + time;
        while self.clock.get() < end {
            self.clock.set(self.clock.get() + Duration::from_millis(20));
            slint::platform::update_timers_and_animations();
        }
    }

    fn press(&self, key: impl Into<SharedString>) {
        let text = key.into();
        let window = self.main.window();
        window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        window.dispatch_event(WindowEvent::KeyReleased { text });
        self.wait(Duration::from_millis(20));
    }

    fn tab(&self, times: usize) {
        for _ in 0..times {
            self.press(Key::Tab);
        }
    }
}

/// Changes what the viewer changes, as far as buttons go away with it.
fn answer(main: &MainWindow, action: Action) {
    let show = main.global::<Show>();
    match action {
        Action::GoThere => show.set_person(Person {
            is_here: true,
            ..show.get_person()
        }),
        Action::Toggle => show.set_friends(ModelRc::default()),
        Action::GoBack => show.set_note(Note::None),
        Action::ResetObject => {
            main.invoke_focus_view();
            show.set_object(Object::default());
        }
        Action::Clear => {
            main.invoke_focus_view();
            show.set_has_person(false);
            show.set_has_object(false);
        }
        Action::List => main.invoke_toggle_list(),
        _ => {}
    }
}

fn list<T: Clone + 'static>(items: impl IntoIterator<Item = T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from_iter(items))
}

/// Uses every control, and checks after each that the next key still does something.
///
/// `expected` has buttons that have to be among them.
fn keys_arrive_after_every_control(width: u32, expected: &[Action], prepare: impl Fn(&Typist)) {
    let typist = Typist::new(width);
    let mut used = Vec::new();
    for control in 1..CONTROLS {
        typist.reset();
        prepare(&typist);
        typist.wait(SLIDE);
        typist.tab(control);
        typist.press(Key::Return);
        typist.wait(SLIDE);
        // This leaves menus, dialogs and the search.
        typist.press(Key::Escape);
        typist.wait(SLIDE);
        typist.typed.borrow_mut().clear();
        typist.press("f");
        let asked = typist.asked.borrow();
        assert_eq!(
            *typist.typed.borrow(),
            ["f"],
            "no key arrives after control {control}, which asked for {asked:?}"
        );
        used.extend(asked.iter().map(|(action, _)| *action));
    }
    for action in expected {
        assert!(used.contains(action), "{action:?} has no button");
    }
}

#[test]
fn keys_arrive_after_every_control_of_a_wide_window() {
    keys_arrive_after_every_control(1600, &PERSON, |_| {});
}

#[test]
fn keys_arrive_after_every_control_of_a_narrow_window() {
    keys_arrive_after_every_control(700, &PERSON, |_| {});
}

/// Opens a page of the settings with everything that it can have.
fn show_settings(typist: &Typist, page: i32) {
    let show = typist.main.global::<Show>();
    show.set_has_voxels(true);
    show.set_has_map(true);
    typist.main.set_has_settings(true);
    typist.main.set_settings_page(page);
}

#[test]
fn keys_arrive_after_every_control_with_the_settings_of_the_view() {
    let expected = [Action::Look, Action::Grow, Action::Animals];
    keys_arrive_after_every_control(1600, &expected, |typist| show_settings(typist, 0));
}

#[test]
fn keys_arrive_after_every_control_with_the_settings_of_the_graphics() {
    let expected = [
        Action::Resolution,
        Action::Textures,
        Action::Edges,
        Action::Calm,
    ];
    keys_arrive_after_every_control(1600, &expected, |typist| show_settings(typist, 1));
}

#[test]
fn keys_arrive_after_every_control_without_the_list() {
    keys_arrive_after_every_control(1600, &[Action::List], |typist| {
        typist.main.set_keeps_list(false);
    });
}

/// Lists objects, of which one is picked.
fn show_scene(typist: &Typist) {
    let show = typist.main.global::<Show>();
    show.set_objects(list([Row::default()]));
    show.set_object(Object {
        x: "1.5".into(),
        is_changed: true,
        is_drawn: true,
        collider: "Collider".into(),
        can_pass: true,
        ..Object::default()
    });
    show.set_has_object(true);
    typist.main.set_tab(2);
}

#[test]
fn keys_arrive_after_every_control_of_the_scene_in_a_wide_window() {
    keys_arrive_after_every_control(1600, &OBJECT, show_scene);
}

#[test]
fn keys_arrive_after_every_control_of_the_scene_in_a_narrow_window() {
    keys_arrive_after_every_control(700, &OBJECT, show_scene);
}

#[test]
fn numbers_are_accepted_for_what_they_were_typed_for() {
    let typist = Typist::new(1600);
    let main = &typist.main;
    show_scene(&typist);
    let changes = Rc::new(RefCell::new(Vec::<Change>::new()));
    let shared = Rc::clone(&changes);
    main.global::<Do>()
        .on_change(move |object, field, text, steps| {
            shared
                .borrow_mut()
                .push((object, field, text.into(), steps));
        });
    // The first number is somewhere behind the list.
    let find = || {
        main.invoke_focus_view();
        for control in 1..CONTROLS {
            typist.press(Key::Tab);
            typist.press(Key::UpArrow);
            let found = std::mem::take(&mut *changes.borrow_mut());
            if !found.is_empty() {
                return (control, found);
            }
        }
        panic!("no number is there");
    };
    typist.wait(SLIDE);
    let took = || std::mem::take(&mut *changes.borrow_mut());
    assert_eq!(find().1, [(0, Field::X, "1.5".to_owned(), 1)]);
    // What was there is selected, so typing replaces it.
    typist.press("7");
    typist.press(Key::Return);
    assert_eq!(took(), [(0, Field::X, "7".to_owned(), 0)]);
    typist.press(Key::Return);
    typist.press("8");
    typist.press(Key::Escape);
    assert_eq!(took(), []);

    find();
    typist.press("9");
    let show = main.global::<Show>();
    show.set_object(Object {
        number: 3,
        ..show.get_object()
    });
    typist.wait(SLIDE);
    assert_eq!(took(), [(0, Field::X, "9".to_owned(), 0)]);
    typist.press("6");
    typist.press(Key::Tab);
    typist.wait(SLIDE);
    let number = took()
        .first()
        .map(|(object, field, _, steps)| (*object, *field, *steps));
    assert_eq!(number, Some((3, Field::X, 0)));
}

#[test]
fn the_search_is_about_what_is_listed() {
    let typist = Typist::new(1600);
    let main = &typist.main;
    let search = |tab: i32| {
        main.set_tab(tab);
        typist.wait(SLIDE);
        typist.asked.borrow_mut().clear();
        main.invoke_start_search();
        typist.wait(SLIDE);
        typist.press("a");
        (main.get_tab(), typist.asked.borrow().clone())
    };
    let searched: Rc<RefCell<Vec<SharedString>>> = Rc::default();
    let shared = Rc::clone(&searched);
    main.on_searched(move |text| shared.borrow_mut().push(text));
    assert_eq!(search(2), (2, vec![]));
    // Nobody can search in the activity, and names of objects are no names of people.
    assert_eq!(search(1).0, 0);
    assert_eq!(search(2), (2, vec![]));
    assert_eq!(*searched.borrow(), ["a", "a", "a"]);
}

#[test]
fn the_list_leaves_its_room_to_the_view_until_it_comes_back() {
    let typist = Typist::new(1600);
    let main = &typist.main;
    let room = main.get_room().left;
    assert!(room > 300.0);
    main.invoke_toggle_list();
    typist.wait(SLIDE);
    assert_eq!(main.get_room().left, 0.0);
    // A search needs it, and so does whoever hid all cards.
    main.invoke_start_search();
    typist.wait(SLIDE);
    assert_eq!(main.get_room().left, room);
    main.set_has_cards(false);
    main.invoke_toggle_list();
    typist.wait(SLIDE);
    assert_eq!(main.get_room().left, room);
}

#[test]
fn keys_arrive_after_closing_the_list_and_the_search() {
    let typist = Typist::new(700);
    for control in 1..6 {
        typist.reset();
        typist.main.invoke_start_search();
        typist.wait(SLIDE);
        typist.press("a");
        typist.tab(control);
        typist.press(Key::Return);
        typist.wait(SLIDE);
        typist.press(Key::Escape);
        typist.wait(SLIDE);
        typist.typed.borrow_mut().clear();
        typist.press("f");
        assert_eq!(*typist.typed.borrow(), ["f"], "after control {control}");
    }
}

#[test]
fn keys_arrive_after_a_message_went_away_by_itself() {
    let typist = Typist::new(1600);
    for control in 1..CONTROLS {
        typist.reset();
        typist.tab(control);
        typist.main.global::<Show>().set_note(Note::None);
        typist.wait(SLIDE);
        let has_search = typist.main.get_is_searching();
        typist.press("f");
        let is_typed = *typist.typed.borrow() == ["f"];
        assert_ne!(is_typed, has_search, "after control {control}");
    }
}

#[test]
fn the_arrow_keys_go_through_the_activity() {
    let typist = Typist::new(1600);
    let goes = |tabs: usize, more: usize| {
        typist.reset();
        typist.tab(tabs);
        typist.press(Key::Return);
        typist.tab(more);
        typist.press(Key::DownArrow);
        typist.press(Key::Return);
        typist.asked.borrow().contains(&(Action::GoToEvent, 2))
    };
    let found = (1..CONTROLS).any(|tabs| (1..4).any(|more| goes(tabs, more)));
    assert!(found, "no key goes to what comes after the next event");
}

#[test]
fn a_dialog_closes_wherever_the_focus_is() {
    let typist = Typist::new(1600);
    for tabs in 0..4 {
        typist.reset();
        typist.main.invoke_open_help();
        typist.wait(SLIDE);
        typist.press("f");
        assert!(typist.typed.borrow().is_empty(), "the dialog gets all keys");
        typist.tab(tabs);
        typist.press(Key::Escape);
        typist.wait(SLIDE);
        typist.press("f");
        assert_eq!(*typist.typed.borrow(), ["f"], "after {tabs} tabs");
    }
}
