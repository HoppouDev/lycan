//! Finds the animals of Mouse Fishing.

use mat::{Memory, Process, Ptr64, Result};

use crate::types::game_object::GameObject;

/// Is the class of the snail.
pub(crate) const SNAIL: &str = "package.pom.mouse_fishing!Sandbox.Gameplay.Entities.Animals.Snail";
/// Is the class of ducks, which are the only birds.
pub(crate) const DUCK: &str = "package.pom.mouse_fishing!Sandbox.Gameplay.Entities.Animals.Bird";

/// Returns a name that something keeps for as long as it exists, such as `duck 3f2a91c0`.
pub(crate) fn name(sbox: &Process, kind: &str, object: Ptr64<GameObject>) -> Result<String> {
    let object: GameObject = sbox.read(object)?;
    // An id starts with a number of 4 bytes, and that is enough to tell a few things apart.
    let [a, b, c, d, ..] = object.id.0;
    let number = u32::from_le_bytes([a, b, c, d]);
    Ok(format!("{kind} {number:08x}"))
}
