//! Finds the animals, shells and swings of Mouse Fishing, and gives them names.

use glam::{Quat, Vec3};
use lycan_recording::motion::{Motion, Setting};
use mat::{Memory, Ptr64};

use super::motions::{FINE, rounded};
use super::moves::SWING;
use super::{Facts, Look, stored};
use crate::error::Result;
use crate::game::text;
use crate::objects::Object;
use crate::players::world;
use crate::types::game_object::GameObject;
use crate::types::guid::Guid;

/// Is the class that decides what an animal does, and each of them has one.
const ANIMAL: &str = "package.pom.mouse_fishing!Sandbox.Gameplay.Entities.AI.ActorAi";
const DUCK: &str = "package.pom.mouse_fishing!Sandbox.Gameplay.Entities.Animals.Bird";
const BEE: &str =
    "package.pom.mouse_fishing!Sandbox.Gameplay.Entities.Animals.AiStates.InsectFlyToTarget";
const SNAIL: &str = "package.pom.mouse_fishing!Sandbox.Gameplay.Entities.Animals.Snail";
/// Is the class of everything that can be pushed, such as shells and players.
const PUSHED: &str = "Sandbox.Engine!Sandbox.Rigidbody";

/// Holds where an animal, a shell, a swing or a part of fireworks is at one moment, and what its animations follow.
#[derive(Debug)]
pub struct Thing {
    /// Stays the same for as long as it exists, such as `duck 3f2a91c0`.
    pub name: String,
    /// Is the id of the model that gets signals, which only animals have.
    pub(crate) model: Option<Guid>,
    /// Is in the world.
    pub position: Vec3,
    /// Is how it is turned in the world.
    pub turn: Quat,
    /// Has what the animations of an animal follow.
    pub motions: Vec<Motion>,
}

/// Has every animal of a kind that has something to read.
struct Animals {
    ducks: Vec<Part>,
    bees: Vec<Part>,
    snails: Vec<Part>,
}

/// Is a component with its object and all above that one, because that of a bee is further inside.
pub(super) type Part = (Object, Vec<Ptr64<GameObject>>);

/// Reads where all animals, shells and swings are.
pub(super) fn read(look: &Look, facts: &mut Facts) -> Result<()> {
    let mut things = named(look, PUSHED)?;
    things.retain(|(_, name)| name.starts_with("shell"));
    things.extend(named(look, SWING)?);
    things.extend(animals(look)?);
    let animals = Animals {
        ducks: parts(look, DUCK)?,
        bees: parts(look, BEE)?,
        snails: parts(look, SNAIL)?,
    };
    // Whoever has no animations right now is still somewhere.
    let mut result = Ok(());
    for (object, name) in things {
        let snail = own(&animals.snails, object);
        // A snail itself never turns, only its model does.
        let place = match snail {
            Some(snail) => snail.get("ModelRoot")?,
            None => object,
        };
        let Some(place) = world(look.sbox, place)? else {
            continue;
        };
        let (model, motions) = animals.motions(look, object).unwrap_or_else(|e| {
            result = Err(e);
            (None, Vec::new())
        });
        facts.things.push(Thing {
            name,
            model,
            position: place.position,
            turn: place.rotation.into(),
            motions,
        });
    }
    result
}

impl Animals {
    /// Returns the model of an animal and what its animations follow, which others don't have.
    fn motions(
        &self,
        look: &Look,
        object: Ptr64<GameObject>,
    ) -> Result<(Option<Guid>, Vec<Motion>)> {
        let number = |name: &str, number: f32| Motion::Value {
            name: name.into(),
            value: Setting::Number(number),
        };
        let text = |name: &str, text: &str| Motion::Value {
            name: name.into(),
            value: Setting::Text(text.into()),
        };
        let yes = |is_so: bool| f32::from(u8::from(is_so));
        if let Some(duck) = own(&self.ducks, object) {
            let model = look.follow(duck, "_model")?;
            let state = if duck.is("InWater")? { "water" } else { "land" };
            let mut motions = vec![text("bird_state", state)];
            for (name, field, step) in [
                ("move_speed", "AnimMoveSpeed", 1.0),
                ("steer", "Steer", FINE),
                ("idle_look_x", "IdleLookX", FINE),
                ("idle_look_y", "IdleLookY", FINE),
            ] {
                motions.push(number(name, rounded(duck.get(field)?, step)));
            }
            for (name, field) in [
                ("action_jump_up", "AnimJumpUp"),
                ("action_jump_down", "AnimJumpDown"),
            ] {
                motions.push(number(name, yes(duck.is(field)?)));
            }
            for (name, entry) in stored::entries(look, &model)? {
                if name.is("look_at_weight") {
                    motions.push(number("look_at_weight", rounded(entry.number(), FINE)));
                } else if name.is("look_target") {
                    let [x, y, z, _] = entry.numbers.map(f32::from_bits);
                    motions.push(Motion::Value {
                        name: "look_target".into(),
                        value: way(Vec3::new(x, y, z)),
                    });
                }
            }
            return Ok((Some(model.get("_id._a")?), motions));
        }
        if let Some(bee) = own(&self.bees, object) {
            let model = look.follow(bee, "Renderer")?;
            let [state] = stored::read(look, &model, ["bee_state"])?;
            let state = if state == Some(1) { "LANDED" } else { "FLYING" };
            let motions = vec![text("bee_state", state)];
            return Ok((Some(model.get("_id._a")?), motions));
        }
        if let Some(snail) = own(&self.snails, object) {
            let motions = vec![number("hiding", yes(snail.is("Hiding")?))];
            return Ok((None, motions));
        }
        Ok((None, Vec::new()))
    }
}

/// Returns all components of a class.
pub(super) fn parts(look: &Look, class: &str) -> Result<Vec<Part>> {
    let found = look.components(class)?.into_iter();
    let found = found.map(|part| {
        let above = look.above(part.get("GameObject")?)?;
        Ok((part, above))
    });
    found.collect()
}

/// Returns the component that an object or something inside of it has.
pub(super) fn own(parts: &[Part], object: Ptr64<GameObject>) -> Option<&Object> {
    let found = parts.iter().find(|(_, above)| above.contains(&object));
    found.map(|(part, _)| part)
}

/// Returns the direction to a place, seen from the eyes of an animal.
fn way(place: Vec3) -> Setting {
    let degrees = |angle: f32| angle.to_degrees().round() as i16;
    Setting::Way {
        pitch: degrees((-place.z).atan2(place.truncate().length())),
        yaw: degrees(place.y.atan2(place.x)),
    }
}

/// Returns every animal with its name.
pub(super) fn animals(look: &Look) -> Result<Vec<(Ptr64<GameObject>, String)>> {
    named(look, ANIMAL)
}

/// Returns every object with a component of a class, and gives each a name that it keeps.
fn named(look: &Look, class: &str) -> Result<Vec<(Ptr64<GameObject>, String)>> {
    let components = look.components(class)?.into_iter();
    components.map(|component| name(look, &component)).collect()
}

/// Returns the object with a component, and its name with a number that it keeps.
pub(super) fn name(look: &Look, component: &Object) -> Result<(Ptr64<GameObject>, String)> {
    let at: Ptr64<GameObject> = component.get("GameObject")?;
    let object: GameObject = look.sbox.read(at)?;
    // An id starts with a number of 4 bytes, and that is enough to tell a few things apart.
    let [a, b, c, d, ..] = object.id.0;
    let number = u32::from_le_bytes([a, b, c, d]);
    let kind = text(look.sbox, object.name.into())?;
    Ok((at, format!("{kind} {number:08x}")))
}
