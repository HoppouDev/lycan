//! Lets the running game have the same changes as the map in the view.
//!
//! The game undoes them when the connection ends.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy::window::RequestRedraw;
use lycan::edits::{Edit, NewObject, Place, Sender, Value};
use lycan_map::{Error, Fragment, Ids};
use lycan_render::Objects;

use crate::wake::Wake;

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
    /// Means that it changes as well, once it has taken apart the landscape that the object is a piece of.
    Soon,
    /// Means that the game takes the changes of another window.
    Taken,
    /// Means that no running game is shown.
    NoGame,
    /// Means that the game has no hooks, or those of another version.
    NoHooks,
    /// Means that the game does not know the object, because it is only a part of something.
    Part,
}

/// Says how far the game is with a landscape, which it has in one piece at first.
#[derive(Debug)]
enum Landscape {
    /// Means that a thread reads its pieces, and this is never locked for long.
    Read(Mutex<Receiver<Result<Vec<Fragment>, Error>>>),
    /// Means that the game still makes objects of its pieces.
    Sent,
    /// Means that the game has all of them.
    Apart,
    /// Means that it stays in one piece, because its files are missing or have something unknown.
    Whole,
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
    /// Has the landscapes with changed pieces, by their numbers.
    landscapes: HashMap<usize, Landscape>,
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

    /// Returns the process of the game that is shown.
    pub(crate) fn process(&self) -> Option<u32> {
        self.game.as_ref().map(|game| game.process)
    }

    /// Returns what a change of an object does in the running game.
    pub(crate) fn reach(&self, object: &lycan_render::Object) -> Reach {
        let ids = object.known.ids.as_ref();
        let landscape = ids.and_then(|ids| ids.landscape);
        let state = landscape.and_then(|landscape| self.landscapes.get(&landscape));
        match &self.game {
            None => Reach::NoGame,
            Some(_) if ids.is_none() || matches!(state, Some(Landscape::Whole)) => Reach::Part,
            Some(_) if !self.is_welcome() => match self.is_refused {
                true => Reach::Taken,
                false => Reach::NoHooks,
            },
            Some(_) if object.is_drawn() && !can_hide(ids) => Reach::Visible,
            Some(_) if landscape.is_some() && !matches!(state, Some(Landscape::Apart)) => {
                Reach::Soon
            }
            Some(_) => Reach::Game,
        }
    }

    /// Returns everything that changes the reach of an object.
    fn looks(&self) -> (bool, bool, usize) {
        let landscapes = self.landscapes.values();
        let done = landscapes.filter(|one| matches!(one, Landscape::Apart | Landscape::Whole));
        (self.is_welcome(), self.is_refused, done.count())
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
            self.landscapes.clear();
        }
        if !is_busy {
            let landscapes = self.landscapes.values_mut();
            landscapes
                .filter(|one| matches!(one, Landscape::Sent))
                .for_each(|one| *one = Landscape::Apart);
        }
        is_busy && !is_gone
    }

    /// Starts to read each landscape of which someone changed a piece.
    fn read(&mut self, objects: &Objects, wake: Option<&Wake>) {
        // A game that takes the changes of another window would never get the pieces.
        let Some(game) = self.game.as_ref().filter(|_| self.is_welcome()) else {
            return;
        };
        for (number, object) in objects.all().iter().enumerate() {
            let is_changed = objects.moved(number).is_some()
                || !objects.is_visible(number)
                || objects.is_passable(number);
            let ids = object.known.ids.as_ref().filter(|_| is_changed);
            let Some(landscape) = ids.and_then(|ids| ids.landscape) else {
                continue;
            };
            let Some(id) = id(objects, landscape) else {
                continue;
            };
            self.landscapes.entry(landscape).or_insert_with(|| {
                let (sender, news) = mpsc::channel();
                let (map, wake) = (game.scene.clone(), wake.cloned());
                thread::spawn(move || {
                    // Nobody waits any more when the connection ended meanwhile.
                    let _ = sender.send(Fragment::all(&map, id));
                    if let Some(Wake(wake)) = wake {
                        wake();
                    }
                });
                Landscape::Read(Mutex::new(news))
            });
        }
    }

    /// Sends the pieces of landscapes that were read meanwhile, and returns whether there were any.
    fn receive(&mut self, objects: &Objects) -> bool {
        let Some(sender) = &mut self.sender else {
            return false;
        };
        let mut is_any = false;
        for (number, landscape) in &mut self.landscapes {
            let Landscape::Read(news) = landscape else {
                continue;
            };
            let news = news.get_mut().unwrap_or_else(PoisonError::into_inner);
            let fragments = match news.try_recv() {
                Err(TryRecvError::Empty) => continue,
                // The thread ended early, so something is wrong with the files.
                Err(TryRecvError::Disconnected) => None,
                Ok(fragments) => fragments
                    .inspect_err(|e| warn!("Can't take a landscape apart: {e}"))
                    .ok(),
            };
            // They differ when the files changed after the map was read.
            let fragments = fragments.filter(|all| are_pieces(objects, *number, all));
            is_any = true;
            *landscape = match (id(objects, *number), fragments) {
                (Some(parent), Some(fragments)) => {
                    for fragment in fragments {
                        sender.create(&NewObject {
                            parent,
                            id: fragment.object,
                            name: fragment.name,
                            model: fragment.model,
                            json: fragment.json,
                        });
                    }
                    Landscape::Sent
                }
                _ => Landscape::Whole,
            };
        }
        is_any
    }

    /// Tells the game what is different from the last time.
    fn tell(&mut self, objects: &Objects) {
        let Some(sender) = &mut self.sender else {
            return;
        };
        let wanted = wanted(objects, &self.landscapes);
        changes(&self.sent, &wanted)
            .iter()
            .for_each(|edit| sender.push(edit));
        self.sent = wanted;
    }
}

/// Returns the id by which the game knows the object with a number.
fn id(objects: &Objects, number: usize) -> Option<[u8; 16]> {
    Some(objects.get(number)?.known.ids.as_ref()?.object)
}

/// Returns whether these are all pieces that the map in the view has of a landscape.
fn are_pieces(objects: &Objects, landscape: usize, fragments: &[Fragment]) -> bool {
    let ids = objects
        .all()
        .iter()
        .filter_map(|one| one.known.ids.as_ref());
    let ids = ids.filter(|ids| ids.landscape == Some(landscape));
    let known: HashSet<_> = ids.map(|ids| &ids.object).collect();
    let read = fragments.iter().flat_map(|fragment| &fragment.copies);
    read.collect::<HashSet<_>>() == known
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
///
/// Changes of pieces have to wait for the landscape that they are in.
fn wanted(objects: &Objects, landscapes: &HashMap<usize, Landscape>) -> Edits {
    let is_apart = |number: usize| {
        let landscape = landscapes.get(&number);
        matches!(landscape, Some(Landscape::Sent | Landscape::Apart))
    };
    let mut wanted = HashMap::new();
    for (number, object) in objects.all().iter().enumerate() {
        let ids = object.known.ids.as_ref();
        let Some(ids) = ids.filter(|ids| ids.landscape.is_none_or(is_apart)) else {
            continue;
        };
        if let Some(moved) = objects.moved(number) {
            let before = original(ids);
            let landscape = ids.landscape.and_then(|landscape| objects.get(landscape));
            let (old, new) = match landscape {
                None => (object.original(), moved),
                // The view has a piece at its middle, but the game has it where its model starts.
                Some(landscape) => {
                    let old = landscape.original() * before;
                    let start = old.translation - object.original().translation;
                    (old, moved * old.with_translation(start))
                }
            };
            let edit = Edit {
                id: ids.object,
                now: Value::At(place(&within(&before, &old, &new))),
                before: Value::At(place(&before)),
            };
            wanted.insert((ids.object, true), edit);
        }
        // Its pieces replace all of a landscape, but whoever joins has to get it whole.
        let is_replaced = is_apart(number);
        let now = match is_replaced {
            true => Value::Resting,
            false => Value::Enabled(false),
        };
        let is_hidden = is_replaced || !objects.is_shown(number);
        let is_passable = is_replaced || objects.is_passable(number);
        let hidden = ids.models.iter().filter(|_| is_hidden);
        let passable = ids.colliders.iter().filter(|_| is_passable);
        wanted.extend(hidden.chain(passable).map(|id| {
            let edit = Edit {
                id: *id,
                now,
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
    wake: Option<Res<Wake>>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    // The card only has to change when this does.
    let inner = remote.bypass_change_detection();
    let before = inner.looks();
    // A new connection has no landscapes yet, so nothing is missed.
    if inner.connect() || inner.receive(&objects) || objects.is_changed() {
        inner.tell(&objects);
    }
    if inner.flush() {
        redraw.write(RequestRedraw);
    }
    let is_other = inner.looks() != before;
    if is_other || objects.is_changed() {
        inner.read(&objects, wake.as_deref());
    }
    if is_other {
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
        let mut objects = Objects::new(vec![known(None, 5.0, 10), known(Some(0), 10.0, 20)]);
        let whole = HashMap::new();
        assert!(wanted(&objects, &whole).is_empty());
        let mut place = objects.place(0).unwrap();
        place.translation.y = 7.0;
        objects.put(0, &place);
        objects.show(0, false);
        objects.let_pass(1, true);
        let wanted = wanted(&objects, &whole);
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
        let mut undone: Vec<_> = changes(&wanted, &super::wanted(&objects, &whole))
            .iter()
            .map(|edit| (edit.id[0], edit.now == edit.before))
            .collect();
        undone.sort_unstable();
        assert_eq!(undone, [(10, true), (11, true), (21, true)]);
    }

    #[test]
    fn pieces_wait_until_their_landscape_is_apart() {
        let id = |last: u8| [last; 16];
        let known = |at: &Transform, local, first: u8, landscape| lycan_map::Object {
            name: "rock".to_owned(),
            within: String::new(),
            parent: None,
            place: at.translation,
            turn: at.rotation,
            scale: at.scale,
            obstacles: Vec::new(),
            ids: Some(Ids {
                object: id(first),
                local,
                models: vec![id(first + 1)],
                colliders: vec![id(first + 2)],
                landscape,
            }),
        };
        let (landscape, copy) = (at(50.0, 0.7, 2.0), at(-20.0, 2.0, 0.5));
        let whole = landscape.compute_affine();
        let copy = copy.compute_affine();
        let local = whole.inverse() * copy * whole;
        let middle = Transform::from_xyz(30.0, 40.0, 5.0);
        let mut objects = Objects::new(vec![
            known(&landscape, Affine3A::IDENTITY, 1, None),
            known(&middle, local, 4, Some(0)),
        ]);
        let moved = at(-7.0, 1.0, 3.0);
        objects.put(1, &moved);
        objects.let_pass(1, true);
        assert!(wanted(&objects, &HashMap::new()).is_empty());

        let wanted = wanted(&objects, &HashMap::from([(0, Landscape::Sent)]));
        let mut switches: Vec<_> = wanted
            .iter()
            .filter(|((_, is_place), _)| !is_place)
            .collect();
        switches.sort_by_key(|((id, _), _)| *id);
        let switches = switches.iter().map(|((id, _), edit)| (id[0], edit.now));
        let off = Value::Enabled(false);
        assert_eq!(
            switches.collect::<Vec<_>>(),
            [(2, Value::Resting), (3, Value::Resting), (6, off)]
        );
        // Both have each corner of the piece at the same place, although only the view knows its middle.
        let Value::At(now) = wanted[&(id(4), true)].now else {
            panic!("{wanted:?}");
        };
        let now = Affine3A::from_scale_rotation_translation(
            now.scale.into(),
            Quat::from_array(now.turn),
            now.position.into(),
        );
        for corner in [vec3(3.0, -8.0, 1.0), vec3(0.0, 70.0, -4.0)] {
            let game = (whole * now).transform_point3(corner);
            let before = (copy * whole).transform_point3(corner);
            let view = moved.transform_point(before - middle.translation);
            assert!(game.distance(view) < 1e-2, "{game} is not {view}");
        }

        let fragment = |copies: &[u8]| Fragment {
            object: id(9),
            name: String::new(),
            model: Vec::new(),
            json: String::new(),
            copies: copies.iter().map(|copy| id(*copy)).collect(),
        };
        // Without the right files it can only change in the view, whatever the game answers.
        let mut remote = Remote::default();
        remote.meet(Some(Game {
            process: u32::MAX,
            scene: "pond".to_owned(),
        }));
        assert_eq!(remote.reach(&objects.all()[1]), Reach::NoHooks);
        remote.landscapes.insert(0, Landscape::Whole);
        assert_eq!(remote.reach(&objects.all()[1]), Reach::Part);
        assert!(are_pieces(&objects, 0, &[fragment(&[4])]));
        assert!(!are_pieces(&objects, 0, &[fragment(&[4]), fragment(&[7])]));
        assert!(!are_pieces(&objects, 0, &[]));
    }
}
