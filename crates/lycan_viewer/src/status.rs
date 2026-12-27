//! Tells the user what the program does, and what became of it.

use std::path::PathBuf;

use bevy::prelude::*;

/// Is the note at the top of the window.
#[derive(Clone, Debug, Default, PartialEq, Resource)]
pub(crate) enum Status {
    #[default]
    Idle,
    /// Is about something that takes a while.
    Working(String),
    /// Is about a picture, with the part that is finished from 0 to 1.
    Painting(f32),
    /// Is about something that worked.
    Done(String),
    /// Tells where a picture was saved.
    Saved(PathBuf),
    /// Tells how to get back what is hidden.
    Hint(String),
    /// Is how fast the camera flies, in meters per second.
    Speed(f32),
    /// Tells that the shown moment changed, which can be undone.
    Jumped(String),
    /// Tells what went wrong, and what to do about it.
    Problem(String),
}
