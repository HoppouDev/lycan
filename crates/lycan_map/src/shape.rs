//! Is a mesh that can stand in many places, and where it stands.

use glam::{Quat, Vec3};

use crate::mesh::Mesh;

/// Is a mesh that can stand in many places.
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    /// Has the triangles around the middle of the shape.
    pub mesh: Mesh,
    /// Is the number of its material.
    pub material: usize,
    /// Are simpler meshes for when it is far away, with the farthest at the end.
    pub far: Vec<Far>,
}

/// Is a simpler mesh that looks the same from far away.
#[derive(Clone, Debug, PartialEq)]
pub struct Far {
    /// Has the triangles around the middle of the shape.
    pub mesh: Mesh,
    /// Is from how many inches on it can be used, for a copy that is not scaled.
    pub from: f32,
}

/// Is where a shape stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    /// Is the number of the shape.
    pub shape: usize,
    /// Is where the middle of the shape is.
    pub place: Vec3,
    /// Is how the shape is turned.
    pub turn: Quat,
    /// Is how much larger it is on each axis.
    pub scale: Vec3,
    /// Is the number of the object that it is a part of, which drops of dew don't have.
    pub object: Option<usize>,
    /// Says whether it is outside of [`Map::area`](crate::Map::area).
    pub is_outside: bool,
    /// Says whether it throws a shadow, if its material does.
    pub casts_shadow: bool,
}
