//! Mirrors the game's own types, so they can be read from its memory.
//!
//! .NET picks the order of fields itself, so a game update can move them.
//! The test in `mirror.rs` compares these structs with the running game.

#![expect(dead_code, reason = "only some of the fields are read")]

pub(crate) mod animation;
pub(crate) mod call;
pub(crate) mod component;
pub(crate) mod connection_info;
pub(crate) mod dictionary;
pub(crate) mod game_object;
pub(crate) mod game_transform;
pub(crate) mod guid;
pub(crate) mod hash_set;
pub(crate) mod mirror;
pub(crate) mod network_object;
pub(crate) mod participant;
pub(crate) mod player;
pub(crate) mod player_controller;
pub(crate) mod runtime_type;
pub(crate) mod time_until;
pub(crate) mod transform;
