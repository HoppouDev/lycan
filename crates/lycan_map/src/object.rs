//! Has the things of a map that one can tell apart.

use glam::{Affine3A, Quat, Vec3};

use crate::obstacle::Obstacle;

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
    /// Is what the running game knows it by, which pieces of merged models don't have.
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
