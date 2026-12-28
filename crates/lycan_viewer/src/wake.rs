//! Lets threads wake up the program.

use std::sync::Arc;

use bevy::prelude::*;

/// Lets threads tell that they have news, because nothing happens by itself.
#[derive(Clone, Resource)]
pub(crate) struct Wake(pub(crate) Arc<dyn Fn() + Send + Sync>);
