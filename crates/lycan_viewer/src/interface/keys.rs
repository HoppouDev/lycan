//! Lists every key with what it does.
//!
//! The keyboard, the tooltips and the help all use this list, so they always agree.

use bevy::prelude::*;
use lycan_window::{Action, KeyEntry, KeyGroup};
use slint::platform::Key;
use slint::winit_030::winit::keyboard::PhysicalKey;
use slint::{ModelRc, SharedString};

use crate::interface::parts::model;

/// Asks for something that can be done, with the number that goes with it.
#[derive(Clone, Copy, Debug, Message, PartialEq)]
pub(crate) struct Wish(pub(crate) Action, pub(crate) i32);

/// Has the keys that are held while another one is pressed.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Held {
    pub(crate) control: bool,
    pub(crate) shift: bool,
}

/// Is a line of the help.
#[derive(Debug)]
struct Entry {
    keys: &'static [(&'static str, Action, i32)],
    help: &'static str,
}

/// Is a part of the help.
#[derive(Debug)]
struct Group {
    title: &'static str,
    entries: &'static [Entry],
    /// Tells what the mouse does, and keys that only change others.
    mouse: &'static [(&'static str, &'static str)],
}

/// Has every key.
const GROUPS: [Group; 5] = [
    Group {
        title: "People",
        entries: &[
            Entry {
                keys: &[
                    ("\u{2191}", Action::Walk, -1),
                    ("\u{2193}", Action::Walk, 1),
                ],
                help: "Pick someone",
            },
            Entry {
                keys: &[
                    ("PgUp", Action::WalkPages, -1),
                    ("PgDn", Action::WalkPages, 1),
                ],
                help: "A screen up or down",
            },
            Entry {
                keys: &[
                    ("Shift+\u{2191}", Action::WalkAdding, -1),
                    ("Shift+\u{2193}", Action::WalkAdding, 1),
                ],
                help: "Pick several",
            },
            Entry {
                keys: &[("Enter", Action::GoThere, 0)],
                help: "Go to when they were here",
            },
            Entry {
                keys: &[("O", Action::Only, 0)],
                help: "Only their voxels",
            },
            Entry {
                keys: &[("/", Action::Search, 0), ("Ctrl+F", Action::Search, 0)],
                help: "Search a name",
            },
        ],
        mouse: &[("Ctrl+click", "Pick several")],
    },
    Group {
        title: "Time",
        entries: &[
            Entry {
                keys: &[("Space", Action::Play, 0)],
                help: "Play or pause",
            },
            Entry {
                keys: &[
                    ("\u{2190}", Action::Skip, -10),
                    ("\u{2192}", Action::Skip, 10),
                ],
                help: "10 seconds back or forward",
            },
            Entry {
                keys: &[
                    ("Shift+\u{2190}", Action::Skip, -600),
                    ("Shift+\u{2192}", Action::Skip, 600),
                ],
                help: "10 minutes",
            },
            Entry {
                keys: &[("<", Action::Slower, 0), (">", Action::Faster, 0)],
                help: "Slower or faster",
            },
            Entry {
                keys: &[
                    ("Backspace", Action::GoBack, 0),
                    ("Ctrl+Z", Action::GoBack, 0),
                ],
                help: "Back to before a jump",
            },
            Entry {
                keys: &[("[", Action::FromHere, 0), ("]", Action::UntilHere, 0)],
                help: "Voxels start or end now",
            },
            Entry {
                keys: &[("\\", Action::Whole, 0)],
                help: "Voxels of all time",
            },
            Entry {
                keys: &[("G", Action::Grow, 0)],
                help: "Voxels grow while playing",
            },
        ],
        mouse: &[],
    },
    Group {
        title: "View",
        entries: &[
            Entry {
                keys: &[("F", Action::Follow, 0)],
                help: "Follow the picked person",
            },
            Entry {
                keys: &[("E", Action::Eyes, 0)],
                help: "Their view",
            },
            Entry {
                keys: &[("T", Action::Above, 0)],
                help: "2D or 3D",
            },
            Entry {
                keys: &[("M", Action::Map, 0)],
                help: "Show or hide the map",
            },
            Entry {
                keys: &[
                    ("W", Action::PanAhead, 1),
                    ("A", Action::PanSide, -1),
                    ("S", Action::PanAhead, -1),
                    ("D", Action::PanSide, 1),
                    ("Ctrl+\u{2190}", Action::PanSide, -1),
                    ("Ctrl+\u{2192}", Action::PanSide, 1),
                    ("Ctrl+\u{2191}", Action::PanAhead, 1),
                    ("Ctrl+\u{2193}", Action::PanAhead, -1),
                ],
                help: "Move",
            },
            Entry {
                keys: &[
                    ("Ctrl+Shift+\u{2190}", Action::Turn, -45),
                    ("Ctrl+Shift+\u{2192}", Action::Turn, 45),
                    ("Ctrl+Shift+\u{2191}", Action::Tilt, 15),
                    ("Ctrl+Shift+\u{2193}", Action::Tilt, -15),
                ],
                help: "Turn, or look up and down",
            },
            Entry {
                keys: &[
                    ("+", Action::ZoomIn, 0),
                    ("-", Action::ZoomOut, 0),
                    ("=", Action::ZoomIn, 0),
                ],
                help: "Zoom",
            },
            Entry {
                keys: &[("Home", Action::Everything, 0)],
                help: "Show everything",
            },
            Entry {
                keys: &[("H", Action::Hide, 0), ("Ctrl+H", Action::Hide, 0)],
                help: "Hide or show the cards",
            },
        ],
        mouse: &[
            ("Shift", "Move faster"),
            ("Drag", "Look around, or move in 2D"),
            ("Wheel", "Speed, or zoom in 2D and while following"),
            ("Double-click", "Go closer, or follow someone"),
        ],
    },
    Group {
        title: "Voxels",
        entries: &[
            Entry {
                keys: &[("V", Action::NextLook, 0)],
                help: "Surface or fog",
            },
            Entry {
                keys: &[
                    ("1", Action::Detail, 0),
                    ("2", Action::Detail, 1),
                    ("3", Action::Detail, 2),
                ],
                help: "25, 12 or 6 cm",
            },
        ],
        mouse: &[],
    },
    Group {
        title: "Program",
        entries: &[
            Entry {
                keys: &[("L", Action::Live, 0)],
                help: "Watch the running game",
            },
            Entry {
                keys: &[("R", Action::Record, 0)],
                help: "Record, or stop",
            },
            Entry {
                keys: &[("Ctrl+O", Action::Recordings, 0)],
                help: "Open a recording",
            },
            Entry {
                keys: &[("P", Action::Pictures, 0), ("Ctrl+S", Action::Pictures, 0)],
                help: "Save a picture",
            },
            Entry {
                keys: &[
                    ("Ctrl++", Action::LargerText, 0),
                    ("Ctrl+-", Action::SmallerText, 0),
                    ("Ctrl+=", Action::LargerText, 0),
                ],
                help: "Text size",
            },
            Entry {
                keys: &[("Ctrl+0", Action::NormalText, 0)],
                help: "Normal text size",
            },
            Entry {
                keys: &[("Esc", Action::Leave, 0)],
                help: "Back one step",
            },
            Entry {
                keys: &[("?", Action::Help, 0), ("F1", Action::Help, 0)],
                help: "This help",
            },
            Entry {
                keys: &[("Ctrl+Q", Action::Quit, 0)],
                help: "Quit",
            },
        ],
        mouse: &[],
    },
];

/// Are the keys that the help shows in another way, or not at all.
///
/// `=` is typed with the same key as `+`, and four arrows have no room in a line.
const SHOWN: [(&str, Option<&str>); 10] = [
    ("=", None),
    ("Ctrl+=", None),
    ("Ctrl+\u{2190}", Some("Ctrl+arrows")),
    ("Ctrl+\u{2192}", None),
    ("Ctrl+\u{2191}", None),
    ("Ctrl+\u{2193}", None),
    ("Ctrl+Shift+\u{2190}", Some("Ctrl+Shift+arrows")),
    ("Ctrl+Shift+\u{2192}", None),
    ("Ctrl+Shift+\u{2191}", None),
    ("Ctrl+Shift+\u{2193}", None),
];

/// Are the keys that don't write anything, with their names in the list.
const NAMES: [(Key, &str); 14] = [
    (Key::Space, "Space"),
    (Key::Return, "Enter"),
    (Key::Escape, "Esc"),
    (Key::Backspace, "Backspace"),
    (Key::Home, "Home"),
    (Key::End, "End"),
    (Key::PageUp, "PgUp"),
    (Key::PageDown, "PgDn"),
    (Key::UpArrow, "\u{2191}"),
    (Key::DownArrow, "\u{2193}"),
    (Key::LeftArrow, "\u{2190}"),
    (Key::RightArrow, "\u{2192}"),
    (Key::F1, "F1"),
    (Key::Tab, "Tab"),
];

/// Returns every key with what it does.
fn keys() -> impl Iterator<Item = &'static (&'static str, Action, i32)> {
    let entries = GROUPS.iter().flat_map(|group| group.entries);
    entries.flat_map(|entry| entry.keys)
}

/// Returns whether pressing a key by accident would do something, such as while dictating.
fn is_single(name: &str) -> bool {
    name.len() == 1
}

/// Returns the first key for something, or nothing when it has none.
pub(crate) fn name(action: Action, value: i32, has_single_keys: bool) -> &'static str {
    let is_for = |(_, other, number): &&(&str, Action, i32)| (*other, *number) == (action, value);
    let key = keys()
        .filter(is_for)
        .find(|(name, ..)| has_single_keys || !is_single(name));
    key.map_or("", |(name, ..)| name)
}

/// Returns how a key is called in the list.
fn called(text: &str, held: Held) -> Option<String> {
    let letter = text.chars().next()?;
    let special = NAMES.iter().find(|(key, _)| char::from(*key) == letter);
    let name = match special {
        Some((_, name)) => (*name).to_owned(),
        // The keyboard may be locked to capital letters.
        None => text.to_uppercase(),
    };
    Some(match (held.control, held.shift && special.is_some()) {
        (true, true) => format!("Ctrl+Shift+{name}"),
        (true, false) => format!("Ctrl+{name}"),
        (false, true) => format!("Shift+{name}"),
        (false, false) => name,
    })
}

/// Returns what a key does.
pub(crate) fn find(text: &str, held: Held, has_single_keys: bool) -> Option<Wish> {
    let name = called(text, held).filter(|name| has_single_keys || !is_single(name))?;
    let (_, action, value) = keys().find(|(key, ..)| *key == name)?;
    Some(Wish(*action, *value))
}

/// Returns whether holding a key goes on doing the same.
pub(crate) fn repeats(action: Action) -> bool {
    matches!(
        action,
        Action::Walk
            | Action::WalkAdding
            | Action::WalkPages
            | Action::Skip
            | Action::ZoomIn
            | Action::ZoomOut
            | Action::Turn
            | Action::Tilt
            | Action::LargerText
            | Action::SmallerText
    )
}

/// Returns where a key moves the view while it is held, to the right and ahead.
pub(crate) fn way(Wish(action, value): Wish) -> Option<Vec2> {
    match action {
        Action::PanSide => Some(Vec2::X * value as f32),
        Action::PanAhead => Some(Vec2::Y * value as f32),
        _ => None,
    }
}

/// Has the held keys that move the view, with where each of them goes.
#[derive(Debug, Default)]
pub(crate) struct Driving(Vec<(PhysicalKey, Vec2)>);

impl Driving {
    pub(crate) fn press(&mut self, key: PhysicalKey, way: Vec2) {
        self.release(key);
        self.0.push((key, way));
    }

    /// Lets go of a key, and returns whether it moved the view.
    pub(crate) fn release(&mut self, key: PhysicalKey) -> bool {
        let count = self.0.len();
        self.0.retain(|(other, _)| *other != key);
        self.0.len() < count
    }

    pub(crate) fn release_all(&mut self) {
        self.0.clear();
    }

    pub(crate) fn has(&self, key: PhysicalKey) -> bool {
        self.0.iter().any(|(other, _)| *other == key)
    }

    /// Returns where all keys together go, which is nowhere for opposite ones.
    pub(crate) fn way(&self) -> Vec2 {
        self.0.iter().map(|(_, way)| way).sum()
    }
}

/// Returns everything for the help.
pub(crate) fn help() -> ModelRc<KeyGroup> {
    let line = |keys: Vec<&'static str>, text: &'static str| KeyEntry {
        keys: model(keys.into_iter().map(SharedString::from)),
        text: text.into(),
    };
    model(GROUPS.iter().map(|group| {
        let entries = group.entries.iter().map(|entry| {
            let names = entry.keys.iter().filter_map(|(name, ..)| {
                let shown = SHOWN.iter().find(|(other, _)| other == name);
                shown.map_or(Some(*name), |(_, shown)| *shown)
            });
            line(names.collect(), entry.help)
        });
        let mouse = group
            .mouse
            .iter()
            .map(|(mouse, text)| line(vec![mouse], text));
        KeyGroup {
            title: group.title.into(),
            entries: model(entries.chain(mouse)),
        }
    }))
}

#[cfg(test)]
mod tests {
    use slint::winit_030::winit::keyboard::KeyCode;

    use super::*;

    const NONE: Held = Held {
        control: false,
        shift: false,
    };

    #[test]
    fn no_key_does_two_things() {
        let names: Vec<&str> = keys().map(|(name, ..)| *name).collect();
        for (index, name) in names.iter().enumerate() {
            assert!(!names[..index].contains(name), "{name} is there twice");
        }
    }

    #[test]
    fn keys_do_what_the_list_says() {
        let shift = Held {
            shift: true,
            ..NONE
        };
        let control = Held {
            control: true,
            ..NONE
        };
        let both = Held {
            control: true,
            shift: true,
        };
        let up = char::from(Key::UpArrow).to_string();
        for (text, held, wish) in [
            ("f", NONE, Some(Wish(Action::Follow, 0))),
            ("F", shift, Some(Wish(Action::Follow, 0))),
            ("f", control, Some(Wish(Action::Search, 0))),
            ("?", shift, Some(Wish(Action::Help, 0))),
            ("+", control, Some(Wish(Action::LargerText, 0))),
            (&up, NONE, Some(Wish(Action::Walk, -1))),
            (&up, shift, Some(Wish(Action::WalkAdding, -1))),
            ("w", NONE, Some(Wish(Action::PanAhead, 1))),
            (&up, control, Some(Wish(Action::PanAhead, 1))),
            (&up, both, Some(Wish(Action::Tilt, 15))),
            ("z", NONE, None),
        ] {
            assert_eq!(find(text, held, true), wish, "{text:?} with {held:?}");
        }
    }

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

    #[test]
    fn without_single_keys_everything_else_still_works() {
        assert_eq!(find("f", NONE, false), None);
        assert_eq!(find("1", NONE, false), None);
        let space = Some(Wish(Action::Play, 0));
        assert_eq!(find(" ", NONE, false), space);
        // Tooltips name another key where there is one.
        assert_eq!(name(Action::Search, 0, true), "/");
        assert_eq!(name(Action::Search, 0, false), "Ctrl+F");
        assert_eq!(name(Action::Follow, 0, false), "");
    }
}
