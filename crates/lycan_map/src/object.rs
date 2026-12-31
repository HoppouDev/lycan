//! Has the things of a map that one can tell apart.

use glam::{Affine3A, Quat, Vec3};

use crate::obstacle::Obstacle;

/// Is how much the sizes of a landscape on its axes may differ, which only rounding can cause.
const UNEVEN: f32 = 1e-4;

/// Is something on a map that has a name.
///
/// The game merges large parts of a landscape into a few models.
/// Each piece of those is an object as well, and gets its name from its material.
#[derive(Clone, Debug, PartialEq)]
pub struct Object {
    /// Is its name, which others can have too.
    pub name: String,
    /// Has the names of what it is in, such as `Environment/Moss`.
    pub within: String,
    /// Is the number of the object that it moves with, if there is one.
    pub parent: Option<usize>,
    /// Is where it is.
    pub place: Vec3,
    /// Is how it is turned.
    pub turn: Quat,
    /// Is how much larger it is on each axis.
    pub scale: Vec3,
    /// Are what others bump into, and what notices them.
    pub obstacles: Vec<Obstacle>,
    /// Is what the running game knows it by, if anything.
    pub ids: Option<Ids>,
}

/// Has the ids of an object and its components, as they lie in the memory of the game.
#[derive(Clone, Debug, PartialEq)]
pub struct Ids {
    /// Belongs to the object itself.
    pub object: [u8; 16],
    /// Is where it is in the one that it belongs to there, which can be one without a model.
    pub local: Affine3A,
    /// Belong to the components that show its models.
    pub models: Vec<[u8; 16]>,
    /// Belong to its colliders.
    pub colliders: Vec<[u8; 16]>,
    /// Is the number of the landscape that it is a piece of.
    ///
    /// Then its ids are made up, and the game has none of them while the landscape is whole.
    pub landscape: Option<usize>,
}

/// Is what a made up id is for.
#[derive(Clone, Copy)]
pub(crate) enum Owner {
    Object = 1,
    Model,
    Collider,
    /// Has all copies of a piece in it, of which the first one names it.
    Copies,
}

impl Object {
    /// Creates an object at a place that moves with nothing else.
    pub(crate) fn new(name: String, within: String, place: Affine3A) -> Self {
        let (scale, turn, place) = place.to_scale_rotation_translation();
        Object {
            name,
            within,
            parent: None,
            place,
            turn,
            scale,
            obstacles: Vec::new(),
            ids: None,
        }
    }
}

impl Ids {
    /// Makes up the ids of a piece of a landscape, which is the object with this number.
    ///
    /// `piece` has the numbers of its draw call and of itself, and `place` compares it with its first copy.
    /// They are the same each time, and landscapes that can't be taken apart have none for their pieces.
    pub(crate) fn of_piece(
        number: usize,
        landscape: &Object,
        piece: (usize, Option<usize>),
        place: &Affine3A,
    ) -> Option<Self> {
        let ids = landscape.ids.as_ref()?;
        let ([_], [] | [_]) = (&ids.models[..], &ids.colliders[..]) else {
            return None;
        };
        // A turned piece would lose its form in a landscape that is stretched.
        let scale = landscape.scale;
        let [least, most] = [scale.min_element(), scale.max_element()];
        if least <= 0.0 || most - least > most * UNEVEN {
            return None;
        }
        let whole =
            Affine3A::from_scale_rotation_translation(scale, landscape.turn, landscape.place);
        let id = |owner| made_up(ids.object, piece, owner);
        Some(Ids {
            object: id(Owner::Object),
            local: whole.inverse() * *place * whole,
            models: vec![id(Owner::Model)],
            colliders: ids.colliders.iter().map(|_| id(Owner::Collider)).collect(),
            landscape: Some(number),
        })
    }
}

/// Returns an id for something of a piece, which no other piece of any landscape has.
pub(crate) fn made_up(
    landscape: [u8; 16],
    (call, number): (usize, Option<usize>),
    owner: Owner,
) -> [u8; 16] {
    // The smallest pieces have no number, because they are together.
    let number = number.map_or(0, |number| number as u128 + 1);
    let mix = owner as u128 | number << 8 | (call as u128) << 40;
    (u128::from_le_bytes(landscape) ^ mix).to_le_bytes()
}

/// Returns the name of something that is in an object, whose name is after those of all others.
pub(crate) fn join(within: &str, name: &str) -> String {
    match within {
        "" => name.to_owned(),
        _ => format!("{within}/{name}"),
    }
}

/// Returns the name of a file without its folders and its ending.
pub(crate) fn stem(path: &str) -> &str {
    let file = path.rsplit('/').next().unwrap_or(path);
    file.split('.').next().unwrap_or(file)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn no_two_pieces_share_an_id() {
        let numbers = [None, Some(0), Some(1), Some(70_000)];
        let owners = [Owner::Object, Owner::Model, Owner::Collider, Owner::Copies];
        let ids = (0..300).flat_map(|call| {
            let ids = move |number| owners.map(|owner| made_up([5; 16], (call, number), owner));
            numbers.map(ids).into_iter().flatten()
        });
        let ids: HashSet<_> = ids.collect();
        assert_eq!(ids.len(), 300 * numbers.len() * owners.len());
        assert!(!ids.contains(&[5; 16]));
    }

    #[test]
    fn a_piece_is_in_its_landscape_where_it_is_on_the_map() {
        let whole = |scale| {
            let turn = Quat::from_rotation_z(0.7);
            Affine3A::from_scale_rotation_translation(scale, turn, Vec3::new(50.0, 60.0, 7.0))
        };
        let landscape = |scale, colliders| Object {
            ids: Some(Ids {
                object: [9; 16],
                local: Affine3A::IDENTITY,
                models: vec![[1; 16]],
                colliders,
                landscape: None,
            }),
            ..Object::new("ground".to_owned(), String::new(), whole(scale))
        };
        let copy = Affine3A::from_scale_rotation_translation(
            Vec3::splat(0.5),
            Quat::from_rotation_x(2.0),
            Vec3::new(300.0, -20.0, 5.0),
        );
        let even = Vec3::splat(2.0);
        let ids =
            |scale, colliders| Ids::of_piece(4, &landscape(scale, colliders), (3, Some(0)), &copy);
        let known = ids(even, vec![[2; 16]]).unwrap();
        assert_eq!((known.landscape, known.colliders.len()), (Some(4), 1));
        // The model of a landscape has corners in it, and pieces are compared on the map.
        let corner = Vec3::new(8.0, -3.0, 1.0);
        let shown = (whole(even) * known.local).transform_point3(corner);
        let expected = copy.transform_point3(whole(even).transform_point3(corner));
        assert!(shown.distance(expected) < 1e-3, "{shown} is not {expected}");

        assert!(ids(even, Vec::new()).unwrap().colliders.is_empty());
        assert_eq!(ids(even, vec![[2; 16], [3; 16]]), None);
        for stretched in [Vec3::new(2.0, 2.0, 2.1), Vec3::new(-2.0, 2.0, 2.0)] {
            assert_eq!(ids(stretched, Vec::new()), None);
        }
    }
}
