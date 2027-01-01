//! Lets the processor say how each new particle begins. This file is not part of the original.

use bevy::prelude::*;
use bytemuck::{Pod, Zeroable};

/// Says how a particle begins, in the units of the world.
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct SpawnPoint {
    /// Is where it begins.
    pub place: [f32; 3],
    /// Is for how many seconds it is there already, and negative if it begins later in this frame.
    pub age: f32,
    /// Is how fast it moves at first.
    pub velocity: [f32; 3],
    /// Is for how many seconds it lives.
    pub life: f32,
    /// Is its color with its alpha.
    pub color: [f32; 4],
    /// Moves it without any friction.
    pub drift: [f32; 3],
    /// Is how much faster it falls each second.
    pub gravity: f32,
    /// Are its size at the start and at the end, how much higher than wide it is, and its roll.
    pub shape: [f32; 4],
    /// Is how much friction slows it down.
    pub damping: f32,
    /// Is how fast its own time goes.
    pub pace: f32,
    /// Is a random number for whatever its sort picks.
    pub pick: f32,
    /// Is 1 if the gravity only grows up to its value over the whole life, 0 if it stays the same, and 2 for a curve of its own.
    pub ramp: f32,
}

/// Lets an effect start one particle for each of these in this frame, instead of those of its spawner.
///
/// The code of an init modifier finds its own as `spawn_points[(*spawner).first_point + location.update_index]`.
#[derive(Clone, Component, Debug, Default, PartialEq)]
pub struct SpawnPoints(pub Vec<SpawnPoint>);
