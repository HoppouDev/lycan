//! Reads who is online and where they are from the running game, and records it.

#![forbid(unsafe_code)]

pub mod background;
pub mod clock;
pub mod control;
pub mod players;
pub mod recorder;
pub mod server;
pub mod session;
pub mod tape;

mod game;
mod types;
