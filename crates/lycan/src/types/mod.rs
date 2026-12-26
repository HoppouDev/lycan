//! Mirrors the game's own types, so they can be read from its memory.

#[expect(dead_code, reason = "only some of the fields are read")]
pub(crate) mod collections;
pub(crate) mod mirror;
#[expect(dead_code, reason = "only some of the fields are read")]
pub(crate) mod network;
#[expect(dead_code, reason = "only some of the fields are read")]
pub(crate) mod sandbox;
pub(crate) mod transform;
