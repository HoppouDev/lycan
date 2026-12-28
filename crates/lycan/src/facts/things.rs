//! Finds the animals and shells of Mouse Fishing, and gives them names.

use glam::Vec3;
use mat::{Memory, Ptr64};

use super::{Facts, Look};
use crate::error::Result;
use crate::game::text;
use crate::objects::Object;
use crate::players::world;
use crate::types::game_object::GameObject;

/// Is the class that decides what an animal does, and each of them has one.
const ANIMAL: &str = "package.pom.mouse_fishing!Sandbox.Gameplay.Entities.AI.ActorAi";
const SNAIL: &str = "package.pom.mouse_fishing!Sandbox.Gameplay.Entities.Animals.Snail";
/// Is the class of everything that can be pushed, such as shells and players.
const PUSHED: &str = "Sandbox.Engine!Sandbox.Rigidbody";

/// Holds where an animal or a shell is at one moment.
#[derive(Debug)]
pub(crate) struct Thing {
    /// Stays the same for as long as it exists, such as `duck 3f2a91c0`.
    pub(crate) name: String,
    /// Is in the world.
    pub(crate) position: Vec3,
    /// Is where it faces in degrees from -180 to 180, with 0 along +x and 90 along +y.
    pub(crate) yaw: f32,
}

/// Reads where all animals and shells are.
pub(super) fn read(look: &Look, facts: &mut Facts) -> Result<()> {
    let mut things = named(look, PUSHED)?;
    things.retain(|(_, name)| name.starts_with("shell"));
    things.extend(animals(look)?);
    let snails = look.components(SNAIL)?;
    for (object, name) in things {
        let is_this = |snail: &&Object| snail.get("GameObject").is_ok_and(|at| object == at);
        // A snail itself never turns, only its model does.
        let model = match snails.iter().find(is_this) {
            Some(snail) => snail.get("ModelRoot")?,
            None => object,
        };
        if let Some(place) = world(look.sbox, model)? {
            facts.things.push(Thing {
                name,
                position: place.position,
                yaw: place.rotation.yaw(),
            });
        }
    }
    Ok(())
}

/// Returns every animal with its name.
pub(super) fn animals(look: &Look) -> Result<Vec<(Ptr64<GameObject>, String)>> {
    named(look, ANIMAL)
}

/// Returns every object with a component of a class, and gives each a name that it keeps.
fn named(look: &Look, class: &str) -> Result<Vec<(Ptr64<GameObject>, String)>> {
    let components = look.components(class)?.into_iter();
    let named = components.map(|component| {
        let at: Ptr64<GameObject> = component.get("GameObject")?;
        let object: GameObject = look.sbox.read(at)?;
        // An id starts with a number of 4 bytes, and that is enough to tell a few things apart.
        let [a, b, c, d, ..] = object.id.0;
        let number = u32::from_le_bytes([a, b, c, d]);
        let kind = text(look.sbox, object.name.into())?;
        Ok((at, format!("{kind} {number:08x}")))
    });
    named.collect()
}
