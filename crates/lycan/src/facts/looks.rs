//! Tells what everyone looks like, and who is about to change that.

use glam::Vec3;
use lycan_recording::change::Channel;
use mat::{Memory, Ptr64};

use super::{Facts, Look};
use crate::error::Result;
use crate::game::text;
use crate::objects::Object;
use crate::players::world;
use crate::types::game_object::GameObject;

const TWEEN: &str = "package.pom.mouse_fishing!Sandbox.Gameplay.Events.GameEventTweenPlayer";

/// Is how close to a spot somebody has to be to stand on it, in game units.
const NEAR: f32 = 20.0;

/// Reads what everyone wears, and the colors of their bodies.
pub(super) fn read(look: &Look, facts: &mut Facts) -> Result<()> {
    look.each(|player, mouse| {
        let outfit = outfit(look, mouse)?;
        facts.add(Some(player), Channel::Outfit, [outfit.into()]);
        Ok(())
    })
}

/// Returns what everyone wears with their place in the samples, except for those who can't be read right now.
pub(crate) fn outfits(look: &Look) -> Vec<(usize, String)> {
    let mut outfits = Vec::new();
    // The others are still read when someone fails.
    let _ = look.each(|player, mouse| {
        outfits.push((player, outfit(look, mouse)?));
        Ok(())
    });
    outfits
}

/// Returns what someone wears and the colors of their body, as [`Channel::Outfit`] has it.
fn outfit(look: &Look, mouse: &Object) -> Result<String> {
    let controller = look.follow(mouse, "CustomizationController")?;
    let mut outfit = Vec::new();
    for part in look.list(&controller, "LogicInstances")? {
        let part = look.read(part)?;
        let [name, item] = ["LinkedValueId", "SyncedString"].map(|field| look.text(&part, field));
        outfit.extend(describe(&name?, &item?, part.get("SyncedColor.r")?));
    }
    Ok(outfit.join(" "))
}

/// Reads who dresses, which others only notice by where somebody stands still.
pub(super) fn dressing(look: &Look, facts: &mut Facts) -> Result<()> {
    let spots = spots(look)?;
    look.each(|player, mouse| {
        let is_still = mouse.is("_bodyMotionDisabled")?;
        let place = look.samples[player].position;
        let mut spots = spots
            .iter()
            .filter(|(_, spot)| is_still && spot.distance(place) < NEAR);
        let kind = spots.next().map_or(0, |(kind, _)| *kind);
        facts.add(Some(player), Channel::Dressing, [kind.into()]);
        Ok(())
    })
}

/// Returns where the game moves people who dress, each with the value of its [channel](Channel::Dressing).
fn spots(look: &Look) -> Result<Vec<(u32, Vec3)>> {
    let mut spots = Vec::new();
    for event in look.components(TWEEN)? {
        let object: Ptr64<GameObject> = event.get("GameObject")?;
        let object: GameObject = look.sbox.read(object)?;
        let place: GameObject = look.sbox.read(object.parent)?;
        let kind = match text(look.sbox, place.name.into())?.as_str() {
            "CustomizeCharacter" => 1,
            "CustomizeCharacterShop" => 2,
            _ => continue,
        };
        if let Some(target) = world(look.sbox, event.get("Target")?)? {
            spots.push((kind, target.position));
        }
    }
    Ok(spots)
}

/// Describes a part of an outfit, which is an item or a color, and nothing when there is neither.
fn describe(name: &str, item: &str, [red, green, blue, alpha]: [f32; 4]) -> Option<String> {
    if !item.is_empty() {
        return Some(format!("{name}={item}"));
    }
    let [red, green, blue] = [red, green, blue].map(|part| (part * 255.0).round() as u8);
    (alpha > 0.0).then(|| format!("{name}=#{red:02x}{green:02x}{blue:02x}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_is_an_item_or_a_color_or_missing() {
        let none = [0.0; 4];
        assert_eq!(describe("hair", "hair_2", none).unwrap(), "hair=hair_2");
        assert_eq!(describe("glasses", "", none), None);
        let black = [0.0, 0.0, 0.0, 1.0];
        assert_eq!(
            describe("eye_color", "", black).unwrap(),
            "eye_color=#000000"
        );
        let color = [1.0, 0.5, 0.013, 1.0];
        assert_eq!(describe("top", "", color).unwrap(), "top=#ff8003");
    }
}
