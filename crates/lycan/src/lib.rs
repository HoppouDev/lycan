//! Reads who is online and where they are from the running game, and records it.

#![forbid(unsafe_code)]

pub mod clock;
pub mod edits;
pub mod ids;
pub mod players;
pub mod recorder;
pub mod ring;
pub mod server;
pub mod session;

mod error;
mod facts;
mod game;
mod hooks;
mod objects;
mod types;

pub use self::error::Error;
