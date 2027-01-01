//! Changes where the objects of the map are, and whether they are shown.
//!
//! People change objects, and recordings carry those that moved in the game.
//! What the map brought along is never overwritten, so that nothing drifts and every change can be undone.

use std::collections::HashMap;

use bevy::camera::visibility::VisibilityRange;
use bevy::prelude::*;
use lycan_map::Form;
use lycan_recording::METERS;

use super::land::Land;
use super::shadows::Casters;

/// Are all objects of the map that is shown, in the order of [`lycan_map::Map::objects`].
#[derive(Debug, Default, Resource)]
pub struct Objects {
    all: Vec<Object>,
    /// Says whether someone is still moving one.
    is_held: bool,
    /// Says whether the map still shows how it was before.
    is_due: bool,
    /// Says whether the voxels still belong to how it was before.
    is_stale: bool,
    /// Has where something else puts objects at this moment.
    carried: HashMap<usize, Change>,
    /// Has those that are shown somewhere else for that reason.
    carriers: HashMap<usize, Carrier>,
}

/// Is an object that something else moves.
#[derive(Debug, Default)]
struct Carrier {
    /// Are all parts of it and of what is in it, because looking for them takes long.
    parts: Vec<Entity>,
    change: Option<Change>,
}

/// Is an object with how it was changed.
#[derive(Clone, Debug)]
pub struct Object {
    /// Has its name, what it is in, and where the map has it.
    pub known: lycan_map::Object,
    /// Has the lowest and the highest corner of its box, seen from itself in inches.
    space: Option<[Vec3; 2]>,
    /// Is missing while it is where the map has it.
    change: Option<Change>,
    is_hidden: bool,
    /// Says whether what others bump into is shown as lines.
    is_outlined: bool,
    /// Says whether nobody bumps into it any more in the running game.
    is_passable: bool,
    /// Says whether the map shows it, and it is not only there to bump into.
    is_drawn: bool,
}

/// Moves, turns and resizes everything, and keeps its form.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Change {
    turn: Quat,
    factor: f32,
    shift: Vec3,
}

/// Is a copy of a shape that belongs to an object, or a piece of the ground, which belongs to none.
#[derive(Clone, Component, Default)]
pub(super) struct Part {
    pub(super) object: Option<usize>,
    /// Is where the map has it.
    pub(super) place: Transform,
    /// Is from which distances the map shows it.
    pub(super) range: VisibilityRange,
}

impl Change {
    const NONE: Change = Change {
        turn: Quat::IDENTITY,
        factor: 1.0,
        shift: Vec3::ZERO,
    };

    /// Returns what brings something from one place to another.
    fn between(old: &Transform, new: &Transform) -> Self {
        let turn = (new.rotation * old.rotation.inverse()).normalize();
        let factor = largest(new.scale) / largest(old.scale);
        Change {
            turn,
            factor,
            shift: new.translation - turn * (old.translation * factor),
        }
    }

    fn apply(&self, place: &Transform) -> Transform {
        Transform {
            translation: self.turn * (place.translation * self.factor) + self.shift,
            rotation: (self.turn * place.rotation).normalize(),
            scale: place.scale * self.factor,
        }
    }

    /// Returns a change that does the other one first.
    fn after(&self, other: &Change) -> Change {
        Change {
            turn: (self.turn * other.turn).normalize(),
            factor: self.factor * other.factor,
            shift: self.turn * (other.shift * self.factor) + self.shift,
        }
    }

    fn undo(&self, place: &Transform) -> Transform {
        let turn = self.turn.inverse();
        Transform {
            translation: turn * (place.translation - self.shift) / self.factor,
            rotation: (turn * place.rotation).normalize(),
            scale: place.scale / self.factor,
        }
    }
}

/// Returns the largest size of any axis, which is never 0.
fn largest(scale: Vec3) -> f32 {
    scale.abs().max_element().max(1e-6)
}

impl Object {
    /// Returns where the map has it, in inches with z up.
    pub fn original(&self) -> Transform {
        Transform {
            translation: self.known.place,
            rotation: self.known.turn,
            scale: self.known.scale,
        }
    }

    /// Returns whether the map shows anything of it, and it is not only there to bump into.
    pub fn is_drawn(&self) -> bool {
        self.is_drawn
    }
}

impl Object {
    /// Makes the box large enough for corners of something at a place.
    fn cover(&mut self, place: &Transform, corners: &[Vec3]) {
        let to_object = self.known.turn.inverse();
        for corner in corners {
            let corner = to_object * (place.transform_point(*corner) - self.known.place);
            let [low, high] = self.space.unwrap_or([corner; 2]);
            self.space = Some([low.min(corner), high.max(corner)]);
        }
    }
}

impl Objects {
    /// Creates objects that are as the map has them.
    pub fn new(known: Vec<lycan_map::Object>) -> Self {
        let all = known.into_iter().map(|known| Object {
            known,
            space: None,
            change: None,
            is_hidden: false,
            is_outlined: false,
            is_passable: false,
            is_drawn: false,
        });
        Objects {
            all: all.collect(),
            ..Objects::default()
        }
    }

    /// Makes the box of an object large enough for something at a place that the map shows of it.
    pub(super) fn cover(&mut self, object: usize, place: &Transform, corners: &[Vec3]) {
        if let Some(object) = self.all.get_mut(object) {
            object.is_drawn = true;
            object.cover(place, corners);
        }
    }

    /// Gives a box to objects of which the map shows nothing, but that others bump into.
    pub(super) fn enclose_obstacles(&mut self) {
        for object in self.all.iter_mut().filter(|object| !object.is_drawn) {
            let place = object.original();
            for obstacle in object.known.obstacles.clone() {
                if let Form::Own(wire) = &obstacle.form {
                    object.cover(&place, &wire.corners);
                }
            }
        }
    }

    /// Returns all objects in their order.
    pub fn all(&self) -> &[Object] {
        &self.all
    }

    /// Returns the object with this number.
    pub fn get(&self, object: usize) -> Option<&Object> {
        self.all.get(object)
    }

    /// Goes through an object and everything that it moves with.
    fn chain(&self, object: usize) -> impl Iterator<Item = &Object> {
        let next = |object: &&Object| self.all.get(object.known.parent?);
        // No object is its own parent, but files can be broken.
        std::iter::successors(self.all.get(object), next).take(self.all.len())
    }

    /// Returns whether an object is the other one, or comes along with it.
    fn is_in(&self, object: usize, other: usize) -> bool {
        let next = |object: &usize| self.get(*object)?.known.parent;
        let mut chain = std::iter::successors(Some(object), next).take(self.all.len());
        chain.any(|one| one == other)
    }

    /// Returns what moves an object, if anything does.
    fn change(&self, object: usize) -> Option<Change> {
        let mut all: Option<Change> = None;
        let mut next = Some(object);
        // No object is its own parent, but files can be broken.
        for _ in 0..self.all.len() {
            let Some((number, object)) = next.and_then(|next| Some((next, self.get(next)?))) else {
                break;
            };
            // Whoever holds an object moves it on from where it was carried.
            let by_hand = object.change.filter(|_| self.is_held);
            let carried = self.carried.get(&number).filter(|_| by_hand.is_none());
            if let Some(change) = carried.copied().or(object.change) {
                all = Some(all.map_or(change, |inner| change.after(&inner)));
            }
            // It is carried to a place of the world, whatever it is in.
            next = object.known.parent.filter(|_| carried.is_none());
        }
        all
    }

    /// Returns where an object itself was put, without what moved those that it is in.
    pub fn moved(&self, object: usize) -> Option<Transform> {
        let object = self.get(object)?;
        Some(object.change?.apply(&object.original()))
    }

    /// Returns where an object is now, in inches with z up.
    pub fn place(&self, object: usize) -> Option<Transform> {
        let original = self.get(object)?.original();
        Some(match self.change(object) {
            Some(change) => change.apply(&original),
            None => original,
        })
    }

    /// Returns the box around an object, in meters with y up, which is turned like the object.
    ///
    /// Objects of which nothing is shown have none.
    pub fn space(&self, object: usize) -> Option<Transform> {
        let known = self.get(object)?;
        let [low, high] = known.space?;
        let [middle, size] = [low.midpoint(high), high - low];
        let change = self.change(object).unwrap_or(Change::NONE);
        let turned = change.apply(&Transform {
            translation: known.known.place + known.known.turn * middle,
            rotation: known.known.turn,
            scale: size,
        });
        Some(Transform {
            translation: to_view(turned.translation),
            rotation: Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2) * turned.rotation,
            scale: turned.scale * METERS,
        })
    }

    /// Returns whether an object is shown, together with everything it is in.
    pub fn is_shown(&self, object: usize) -> bool {
        self.chain(object).all(|object| !object.is_hidden)
    }

    /// Returns whether an object itself is shown, whatever it is in.
    pub fn is_visible(&self, object: usize) -> bool {
        self.get(object).is_some_and(|object| !object.is_hidden)
    }

    /// Returns whether an object itself differs from the map.
    pub fn differs(&self, object: usize) -> bool {
        self.get(object).is_some_and(|object| {
            let is_other = object.is_hidden || object.is_outlined || object.is_passable;
            is_other || object.change.is_some()
        })
    }

    /// Returns whether the map shows anything of an object, and it is not only there to bump into.
    pub fn is_drawn(&self, object: usize) -> bool {
        self.get(object).is_some_and(Object::is_drawn)
    }

    /// Returns whether what others bump into of an object is shown as lines.
    pub fn is_outlined(&self, object: usize) -> bool {
        self.get(object).is_some_and(|object| object.is_outlined)
    }

    /// Returns all objects with such lines.
    pub(super) fn outlined(&self) -> impl Iterator<Item = usize> {
        let all = self.all.iter().enumerate();
        all.filter_map(|(number, object)| object.is_outlined.then_some(number))
    }

    /// Shows what others bump into of an object as lines, or hides them.
    pub fn outline(&mut self, object: usize, is_outlined: bool) {
        if let Some(object) = self.all.get_mut(object) {
            object.is_outlined = is_outlined && !object.known.obstacles.is_empty();
            self.is_due = true;
        }
    }

    /// Returns whether nobody bumps into an object any more in the running game.
    pub fn is_passable(&self, object: usize) -> bool {
        self.get(object).is_some_and(|object| object.is_passable)
    }

    /// Says whether everyone gets through an object in the running game, which looks the same here.
    pub fn let_pass(&mut self, object: usize, is_passable: bool) {
        if let Some(object) = self.all.get_mut(object) {
            object.is_passable = is_passable;
        }
    }

    /// Puts an object somewhere else, with everything in it.
    ///
    /// It keeps its form, so only the largest size counts.
    pub fn put(&mut self, object: usize, place: &Transform) {
        let Some(known) = self.get(object) else {
            return;
        };
        let original = known.original();
        let above = known.known.parent.and_then(|parent| self.change(parent));
        let place = above.map_or(*place, |above| above.undo(place));
        self.all[object].change = Some(Change::between(&original, &place));
        self.is_due = true;
    }

    /// Shows or hides an object with everything in it.
    pub fn show(&mut self, object: usize, is_shown: bool) {
        if let Some(object) = self.all.get_mut(object) {
            object.is_hidden = !is_shown;
            self.is_due = true;
        }
    }

    /// Puts objects where a recording or the running game has them now, in inches with z up, and all others back.
    ///
    /// Everything in them comes along, and this never counts as a change by somebody.
    /// It is meant for every frame, so voxels do not start over.
    pub fn carry(&mut self, places: impl IntoIterator<Item = (usize, Vec3, Quat)>) {
        let places = places.into_iter().filter_map(|(object, place, turn)| {
            let original = self.all.get(object)?.original();
            let place = Transform {
                translation: place,
                rotation: turn,
                scale: original.scale,
            };
            Some((object, Change::between(&original, &place)))
        });
        self.carried = places.collect();
    }

    /// Returns the corners of the boxes around all carried objects, in meters with y up.
    pub(super) fn carried_corners(&self) -> impl Iterator<Item = Vec3> {
        let boxes = self
            .carriers
            .keys()
            .filter_map(|object| self.space(*object));
        boxes.flat_map(|space| {
            let sides = [-0.5, 0.5];
            let corners = sides.map(|x| sides.map(|y| sides.map(|z| vec3(x, y, z))));
            let corners = corners.into_iter().flatten().flatten();
            corners.map(move |corner| space.transform_point(corner))
        })
    }

    /// Undoes all changes of an object.
    pub fn reset(&mut self, object: usize) {
        if let Some(object) = self.all.get_mut(object) {
            (object.change, object.is_hidden) = (None, false);
            (object.is_outlined, object.is_passable) = (false, false);
            self.is_due = true;
        }
    }

    /// Says whether someone is still moving an object, so that voxels wait until it stays.
    pub fn hold(&mut self, is_held: bool) {
        self.is_held = is_held;
    }

    /// Returns whether someone is still moving an object.
    pub fn is_held(&self) -> bool {
        self.is_held
    }
}

/// Returns a place on the map in meters with y up.
fn to_view(place: Vec3) -> Vec3 {
    vec3(place.x, place.z, -place.y) * METERS
}

/// Lets the map show what was changed.
pub(super) fn follow(
    mut land: ResMut<Land>,
    mut objects: ResMut<Objects>,
    mut casters: ResMut<Casters>,
    mut parts: Query<(
        &Part,
        &mut Transform,
        &mut Visibility,
        Option<&mut VisibilityRange>,
    )>,
) {
    if !land.is_there() && !objects.all.is_empty() {
        *objects = Objects::default();
    }
    let objects = objects.bypass_change_detection();
    if std::mem::take(&mut objects.is_due) {
        for (part, mut place, mut visibility, range) in &mut parts {
            let Some(object) = part.object else {
                continue;
            };
            let change = objects.change(object);
            let new = change.map_or(part.place, |change| change.apply(&part.place));
            place.set_if_neq(new);
            visibility.set_if_neq(match objects.is_shown(object) {
                true => Visibility::Inherited,
                false => Visibility::Hidden,
            });
            if let Some(mut range) = range {
                range.set_if_neq(scaled(&part.range, change.map_or(1.0, |c| c.factor)));
            }
        }
        // Shadows are kept, and would stay where they were.
        casters.looks += 1;
        objects.is_stale = true;
    }
    if objects.is_stale && !objects.is_held {
        objects.is_stale = false;
        land.bypass_change_detection().refresh();
    }
}

/// Shows carried objects where they are now.
pub(super) fn carry(
    mut objects: ResMut<Objects>,
    mut casters: ResMut<Casters>,
    known: Query<(Entity, &Part)>,
    mut places: Query<(&Part, &mut Transform)>,
) {
    let objects = objects.bypass_change_detection();
    if objects.carried.is_empty() && objects.carriers.is_empty() {
        return;
    }
    let mut carriers = std::mem::take(&mut objects.carriers);
    for object in objects.carried.keys() {
        if carriers.contains_key(object) {
            continue;
        }
        let parts = known.iter().filter(|(_, part)| {
            let part = part.object;
            part.is_some_and(|part| objects.is_in(part, *object))
        });
        let parts: Vec<Entity> = parts.map(|(entity, _)| entity).collect();
        // The map may come only after its objects.
        if !parts.is_empty() {
            let change = None;
            carriers.insert(*object, Carrier { parts, change });
            casters.looks += 1;
        }
    }
    let mut has_moved = false;
    carriers.retain(|object, carrier| {
        let change = objects.change(*object);
        if carrier.change != change {
            carrier.change = change;
            has_moved = true;
            for entity in &carrier.parts {
                let Ok((part, mut place)) = places.get_mut(*entity) else {
                    continue;
                };
                let change = part.object.and_then(|object| objects.change(object));
                place.set_if_neq(change.map_or(part.place, |change| change.apply(&part.place)));
            }
        }
        let is_carried = objects.carried.contains_key(object);
        casters.looks += u32::from(!is_carried);
        is_carried
    });
    // Only the shadows near them are drawn again.
    casters.moves += u32::from(has_moved);
    objects.carriers = carriers;
}

/// Returns between which distances something is shown that is so many times as large.
fn scaled(range: &VisibilityRange, factor: f32) -> VisibilityRange {
    let margin = |margin: &std::ops::Range<f32>| margin.start * factor..margin.end * factor;
    VisibilityRange {
        start_margin: margin(&range.start_margin),
        end_margin: margin(&range.end_margin),
        use_aabb: range.use_aabb,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Returns a billboard with a sign in it, and a rock.
    fn objects() -> Objects {
        let object = |name: &str, parent, place: Vec3, turn: f32| lycan_map::Object {
            name: name.to_owned(),
            within: String::new(),
            parent,
            place,
            turn: Quat::from_rotation_z(turn),
            scale: vec3(2.0, 1.0, 1.0),
            obstacles: Vec::new(),
            ids: None,
        };
        Objects::new(vec![
            object("billboard", None, vec3(100.0, 50.0, 0.0), 0.5),
            object("sign", Some(0), vec3(110.0, 50.0, 30.0), 0.5),
            object("rock", None, Vec3::ZERO, 0.0),
        ])
    }

    fn assert_near(one: Transform, other: Transform) {
        assert!(
            one.translation.distance(other.translation) < 1e-3
                && one.rotation.angle_between(other.rotation) < 1e-3
                && one.scale.distance(other.scale) < 1e-4,
            "{one:?} is not {other:?}"
        );
    }

    #[test]
    fn what_is_in_an_object_comes_along() {
        let mut objects = objects();
        let old = [0, 1, 2].map(|object| objects.place(object).unwrap());
        let mut new = old[0];
        new.translation += vec3(5.0, 0.0, 1.0);
        new.rotate_z(std::f32::consts::FRAC_PI_2);
        new.scale *= 2.0;
        objects.put(0, &new);
        assert_near(objects.place(0).unwrap(), new);
        // The sign was 10 to the east and 30 above, and is twice as far to the north now.
        let sign = objects.place(1).unwrap();
        assert_near(
            sign,
            Transform {
                translation: vec3(105.0, 70.0, 61.0),
                rotation: new.rotation,
                scale: new.scale,
            },
        );
        assert_eq!(objects.place(2), Some(old[2]));
        objects.show(0, false);
        assert!(!objects.is_shown(1) && objects.is_shown(2));
        assert!(!objects.differs(1));

        // It can still go anywhere itself, and stays there relative to the billboard.
        objects.put(1, &old[1]);
        assert_near(objects.place(1).unwrap(), old[1]);
        objects.reset(1);
        assert_near(objects.place(1).unwrap(), sign);
        objects.reset(0);
        let reset = [0, 1, 2].map(|object| objects.place(object).unwrap());
        assert_eq!(reset, old);
        assert!(objects.is_shown(1) && !objects.differs(0));
    }

    #[test]
    fn a_carried_object_takes_its_parts_along() {
        let mut app = App::new();
        app.insert_resource(objects())
            .init_resource::<Casters>()
            .add_systems(Update, carry);
        let place = Transform::from_xyz(110.0, 50.0, 30.0);
        let part = Part {
            object: Some(1),
            place,
            ..default()
        };
        let part = app.world_mut().spawn((part, place)).id();
        let old = app.world().resource::<Objects>().place(0).unwrap();
        let mut carry = |places: &[(usize, Vec3, Quat)]| {
            let mut objects = app.world_mut().resource_mut::<Objects>();
            objects.carry(places.iter().copied());
            app.update();
            let moves = app.world().resource::<Casters>().moves;
            (*app.world().get::<Transform>(part).unwrap(), moves)
        };
        let higher = (0, old.translation + Vec3::Z * 9.0, old.rotation);
        for _ in 0..2 {
            let (found, moves) = carry(&[higher]);
            assert_near(found, place.with_translation(vec3(110.0, 50.0, 39.0)));
            assert_eq!(moves, 1, "shadows are only drawn again after a movement");
        }
        assert_eq!(carry(&[]), (place, 2));
    }

    #[test]
    fn the_user_wins_while_holding_something() {
        let mut objects = objects();
        let old = objects.place(0).unwrap();
        objects.carry([(0, Vec3::ZERO, old.rotation)]);
        assert_near(objects.place(0).unwrap(), old.with_translation(Vec3::ZERO));
        assert!(!objects.differs(0), "nobody changed it");
        let held = old.with_translation(Vec3::ONE);
        objects.hold(true);
        assert_near(objects.place(0).unwrap(), old.with_translation(Vec3::ZERO));
        objects.put(0, &held);
        assert_near(objects.place(0).unwrap(), held);
        objects.hold(false);
        assert_near(objects.place(0).unwrap(), old.with_translation(Vec3::ZERO));
    }

    #[test]
    fn boxes_are_turned_with_their_objects() {
        let mut objects = objects();
        assert_eq!(objects.space(0), None);
        let corners = [-1.0, 1.0].map(|x| [-1.0, 1.0].map(|y| [0.0, 4.0].map(|z| vec3(x, y, z))));
        let corners: Vec<Vec3> = corners.into_iter().flatten().flatten().collect();
        let place = objects.place(0).unwrap();
        objects.cover(0, &place, &corners);
        let space = objects.space(0).unwrap();
        assert!((space.scale / METERS).distance(vec3(4.0, 2.0, 4.0)) < 1e-3);
        assert!((space.translation / METERS).distance(vec3(100.0, 2.0, -50.0)) < 1e-3);
    }
}
