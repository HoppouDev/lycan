//! Lets the running game have the same changes as the map in the view.
//!
//! The game undoes them when the connection ends.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy::window::RequestRedraw;
use lycan::edits::{Edit, Place, Sender, Value};
use lycan_map::Ids;
use lycan_render::Objects;

/// Is how long to wait before looking for the hooks again.
const RETRY: Duration = Duration::from_secs(1);

/// Is the running game that is shown.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Game {
    /// Is the number of its process.
    pub(crate) process: u32,
    pub(crate) scene: String,
}

/// Says what the running game does with a change of an object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reach {
    /// Means that it changes as well.
    Game,
    /// Means that it changes as well, but can't hide the object.
    Visible,
    /// Means that the game takes the changes of another window.
    Taken,
    /// Means that no running game is shown.
    NoGame,
    /// Means that the game has no hooks, or those of another version.
    NoHooks,
    /// Means that the game does not know the object, because it is only a part of something.
    Part,
}

/// Has an edit for each object and component, and says whether it is about a place.
type Edits = HashMap<([u8; 16], bool), Edit>;

/// Keeps the running game like the map in the view.
#[derive(Debug, Default, Resource)]
pub(crate) struct Remote {
    game: Option<Game>,
    /// Is missing while the game takes no changes.
    sender: Option<Sender>,
    /// Says whether the game last closed the connection without an answer, as it does for a second window.
    is_refused: bool,
    /// Has what the game was told, for each object and component.
    sent: Edits,
    tried: Option<Instant>,
}

impl Remote {
    /// Notices which game is shown, or that there is none any more.
    pub(crate) fn meet(&mut self, game: Option<Game>) {
        *self = Remote {
            game,
            ..Remote::default()
        };
    }

    /// Returns what a change of an object does in the running game.
    pub(crate) fn reach(&self, object: &lycan_render::Object) -> Reach {
        match &self.game {
            None => Reach::NoGame,
            Some(_) if own_ids(object).is_none() => Reach::Part,
            Some(_) if !self.is_welcome() => match self.is_refused {
                true => Reach::Taken,
                false => Reach::NoHooks,
            },
            Some(_) if object.is_drawn() && !can_hide(object.known.ids.as_ref()) => Reach::Visible,
            Some(_) => Reach::Game,
        }
    }

    /// Returns whether the game answered that it takes the changes.
    fn is_welcome(&self) -> bool {
        self.sender.as_ref().is_some_and(Sender::is_welcome)
    }

    /// Connects to the hooks, and returns whether that is new.
    fn connect(&mut self) -> bool {
        let game = self.game.as_ref();
        let is_early = self.tried.is_some_and(|tried| tried.elapsed() < RETRY);
        let Some(game) = game.filter(|_| self.sender.is_none() && !is_early) else {
            return false;
        };
        self.sender = Sender::open(game.process, &game.scene).ok();
        self.tried = Some(Instant::now());
        // Without any hooks, there is no other window either.
        self.is_refused &= self.sender.is_some();
        self.sender.is_some()
    }

    /// Sends what waits, and returns whether something still does.
    fn flush(&mut self) -> bool {
        let Some(sender) = &mut self.sender else {
            return false;
        };
        let is_gone = sender.flush().is_err();
        let (is_welcome, is_busy) = (sender.is_welcome(), sender.is_busy());
        if is_gone || is_welcome {
            self.is_refused = !is_welcome;
        }
        if is_gone {
            (self.sender, self.sent) = (None, HashMap::new());
        }
        is_busy && !is_gone
    }

    /// Tells the game what is different from the last time.
    fn tell(&mut self, objects: &Objects) {
        let Some(sender) = &mut self.sender else {
            return;
        };
        let wanted = wanted(objects);
        changes(&self.sent, &wanted)
            .iter()
            .for_each(|edit| sender.push(edit));
        self.sent = wanted;
    }
}

/// Returns the ids of an object, unless the game only has it as a part of something.
fn own_ids(object: &lycan_render::Object) -> Option<&Ids> {
    let ids = object.known.ids.as_ref();
    ids.filter(|ids| ids.landscape.is_none())
}

/// Returns whether the game can hide an object that it shows.
///
/// A prop makes its model in the running game, so the files of the map can lack its id.
fn can_hide(ids: Option<&Ids>) -> bool {
    ids.is_some_and(|ids| !ids.models.is_empty())
}

/// Returns what the game still has to be told, which also undoes what nobody wants any more.
fn changes(sent: &Edits, wanted: &Edits) -> Vec<Edit> {
    let new = wanted
        .iter()
        .filter(|(key, edit)| sent.get(key) != Some(edit));
    let old = sent.iter().filter(|(key, _)| !wanted.contains_key(key));
    let undo = old.map(|(_, old)| Edit {
        now: old.before,
        ..*old
    });
    new.map(|(_, edit)| *edit).chain(undo).collect()
}

/// Returns everything that the game has to change to be like the map in the view.
fn wanted(objects: &Objects) -> Edits {
    let mut wanted = HashMap::new();
    for (number, object) in objects.all().iter().enumerate() {
        let Some(ids) = own_ids(object) else {
            continue;
        };
        if let Some(moved) = objects.moved(number) {
            let before = original(ids);
            let edit = Edit {
                id: ids.object,
                now: Value::At(place(&within(&before, &object.original(), &moved))),
                before: Value::At(place(&before)),
            };
            wanted.insert((ids.object, true), edit);
        }
        let hidden = ids.models.iter().filter(|_| !objects.is_shown(number));
        let passable = ids.colliders.iter();
        let passable = passable.filter(|_| objects.is_passable(number));
        wanted.extend(hidden.chain(passable).map(|id| {
            let edit = Edit {
                id: *id,
                now: Value::Enabled(false),
                before: Value::Enabled(true),
            };
            ((*id, false), edit)
        }));
    }
    wanted
}

/// Returns where the game has an object in the one that it belongs to.
fn original(ids: &Ids) -> Transform {
    let (scale, rotation, translation) = ids.local.to_scale_rotation_translation();
    Transform {
        translation,
        rotation,
        scale,
    }
}

/// Returns a new place on the map as one in the object that something belongs to.
///
/// Its old places say where that object is, which can be one that the map in the view leaves out.
fn within(local: &Transform, old: &Transform, new: &Transform) -> Transform {
    let scale = old.scale / local.scale;
    let turn = old.rotation * local.rotation.inverse();
    let corner = old.translation - turn * (local.translation * scale);
    Transform {
        translation: turn.inverse() * (new.translation - corner) / scale,
        rotation: (turn.inverse() * new.rotation).normalize(),
        scale: new.scale / scale,
    }
}

fn place(at: &Transform) -> Place {
    Place {
        position: at.translation.to_array(),
        scale: at.scale.to_array(),
        turn: at.rotation.to_array(),
    }
}

/// Lets the running game follow the changes.
pub(crate) fn follow(
    objects: Res<Objects>,
    mut remote: ResMut<Remote>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    // Only the answer of the game changes what the card says.
    let inner = remote.bypass_change_detection();
    let before = (inner.is_welcome(), inner.is_refused);
    if inner.connect() || objects.is_changed() {
        inner.tell(&objects);
    }
    if inner.flush() {
        redraw.write(RequestRedraw);
    }
    if (inner.is_welcome(), inner.is_refused) != before {
        remote.set_changed();
    }
}

#[cfg(test)]
mod tests {
    use bevy::math::Affine3A;

    use super::*;

    fn at(x: f32, turn: f32, scale: f32) -> Transform {
        Transform {
            translation: vec3(x, 1.0, 2.0),
            rotation: Quat::from_rotation_z(turn),
            scale: Vec3::splat(scale),
        }
    }

    #[test]
    fn a_place_on_the_map_becomes_one_in_its_parent() {
        let (parent, local) = (at(50.0, 0.7, 2.0), at(3.0, 0.4, 0.5));
        let new = at(80.0, 2.0, 3.0);
        let inside = within(&local, &(parent * local), &new);
        let again = parent * inside;
        assert!(again.translation.distance(new.translation) < 1e-3);
        assert!(again.rotation.angle_between(new.rotation) < 1e-3);
        assert!(again.scale.distance(new.scale) < 1e-4);
    }

    #[test]
    fn a_game_that_refused_a_window_takes_changes_from_another() {
        let mut known = lycan_map::Object {
            name: "box".to_owned(),
            within: String::new(),
            parent: None,
            place: Vec3::ZERO,
            turn: Quat::IDENTITY,
            scale: Vec3::ONE,
            obstacles: Vec::new(),
            ids: Some(Ids {
                object: [1; 16],
                local: Affine3A::IDENTITY,
                models: Vec::new(),
                colliders: Vec::new(),
                landscape: None,
            }),
        };
        assert!(!can_hide(known.ids.as_ref()));
        known.ids.as_mut().unwrap().models.push([2; 16]);
        assert!(can_hide(known.ids.as_ref()));
        let objects = Objects::new(vec![known]);
        let reach = |remote: &Remote| remote.reach(&objects.all()[0]);
        let mut remote = Remote::default();
        remote.meet(Some(Game {
            // No process has this number.
            process: u32::MAX,
            scene: "pond".to_owned(),
        }));
        assert_eq!(reach(&remote), Reach::NoHooks);
        remote.is_refused = true;
        assert_eq!(reach(&remote), Reach::Taken);
        // The game is gone now, and the other window with it.
        assert!(!remote.connect());
        assert_eq!(reach(&remote), Reach::NoHooks);
    }

    #[test]
    fn only_what_differs_from_the_map_goes_to_the_game() {
        let id = |last: u8| [last; 16];
        let known = |parent, x: f32, number: u8| lycan_map::Object {
            name: "box".to_owned(),
            within: String::new(),
            parent,
            place: vec3(x, 0.0, 0.0),
            turn: Quat::IDENTITY,
            scale: Vec3::ONE,
            obstacles: Vec::new(),
            ids: Some(Ids {
                object: id(number),
                local: Affine3A::from_translation(vec3(5.0, 0.0, 0.0)),
                models: vec![id(number + 1)],
                colliders: vec![id(number + 2)],
                landscape: None,
            }),
        };
        let mut part = known(None, 9.0, 30);
        part.ids.as_mut().unwrap().landscape = Some(0);
        let mut objects = Objects::new(vec![known(None, 5.0, 10), known(Some(0), 10.0, 20), part]);
        assert!(wanted(&objects).is_empty());
        let mut place = objects.place(0).unwrap();
        place.translation.y = 7.0;
        objects.put(0, &place);
        objects.show(0, false);
        objects.let_pass(1, true);
        objects.show(2, false);
        let wanted = wanted(&objects);
        // The inner one comes along by itself, but only the outer one hides both.
        let mut keys: Vec<_> = wanted
            .keys()
            .map(|(id, is_place)| (id[0], *is_place))
            .collect();
        keys.sort_unstable();
        assert_eq!(keys, [(10, true), (11, false), (21, false), (22, false)]);
        let Value::At(moved) = wanted[&(id(10), true)].now else {
            panic!("{wanted:?}");
        };
        assert_eq!(moved.position, [5.0, 7.0, 0.0]);
        assert_eq!(wanted[&(id(22), false)].now, Value::Enabled(false));

        // The game hears of each change once, and also that the outer one is as before.
        assert_eq!(changes(&Edits::new(), &wanted).len(), 4);
        assert!(changes(&wanted, &wanted).is_empty());
        objects.reset(0);
        let mut undone: Vec<_> = changes(&wanted, &super::wanted(&objects))
            .iter()
            .map(|edit| (edit.id[0], edit.now == edit.before))
            .collect();
        undone.sort_unstable();
        assert_eq!(undone, [(10, true), (11, true), (21, true)]);
    }
}
