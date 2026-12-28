//! Reads who is online and where they are from the running game, and records it.

#![forbid(unsafe_code)]

pub mod background;
pub mod clock;
pub mod control;
pub mod ids;
pub mod players;
pub mod recorder;
pub mod server;
pub mod session;

mod game;
mod tape;
mod types;
