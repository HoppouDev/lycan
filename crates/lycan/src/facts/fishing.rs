//! Tells how everyone fishes, and which fish they caught or show.

use lycan_recording::change::Channel;
use mat::{Addr, Error, Memory, Ptr64};

use super::{Facts, Look, Word};
use crate::error::Result;
use crate::game::{entries, text};
use crate::objects::Object;
use crate::types::dictionary::{Dictionary, DictionaryEntry};

const ROD: &str = "package.pom.mouse_fishing!Sandbox.Gameplay.Fishing.EquippableLogicFishingRod";
/// Leads to what knows all kinds of fish and all skins of bobbers.
const ITEMS: &str = "[package.pom.mouse_fishing!Sandbox.Gameplay.Managers.ItemManager.instance]";

/// Is the only stage with a fish on the hook.
const MINIGAME: i32 = 4;

/// Stands for no fish.
const NO_FISH: [Word; 3] = [Word::Text(String::new()), Word::Number(0), Word::Number(0)];

/// Reads what people do with their rods, and their fish.
pub(super) fn read(look: &Look, facts: &mut Facts) -> Result<()> {
    each_rod(look, |player, mouse, rod| {
        let player = Some(player);
        let stage: i32 = rod.get("_rodState")?;
        facts.add(player, Channel::Stage, [stage.into()]);
        let animation = look.follow(mouse, "PlayerAnimationController")?;
        // The game leaves a bite behind when the player never started with the minigame.
        let is_biting = stage == MINIGAME && animation.get::<i32>("AnimatorFishingState")? == 1;
        facts.add(player, Channel::Bite, [is_biting.into()]);

        let bobber: [f32; 3] = rod.get("SyncedBobberPosition._vec.X")?;
        // Adding it in every stage keeps the end of a cast from looking like the start of the next one.
        let bobber = bobber.map(|at| (at.round() as i32).into());
        facts.add(player, Channel::Bobber, bobber);

        // Whoever joined during a raid does not know which fish is on the hooks of others.
        let kind: Ptr64 = rod.get("HookedFishData")?;
        let hooked = match stage == MINIGAME && !kind.is_null() {
            true => look.text(&look.read(kind)?, "id")?,
            false => String::new(),
        };
        facts.add(player, Channel::Fish, [hooked.into()]);
        let catch = match rod.get::<Ptr64>("_fishInstance")?.is_null() {
            true => NO_FISH,
            false => {
                let catch = look.follow(rod, "_fishInstanceMetadata")?;
                let size = catch.get("normalizedSize")?;
                fish(look, kind, size, is_shiny(look, &catch)?)?
            }
        };
        facts.add(player, Channel::Catch, catch);
        facts.add(player, Channel::ShownFish, shown(look, mouse)?);
        Ok(())
    })
}

/// Reads what people have on their rods, which they rarely change.
pub(super) fn gear(look: &Look, facts: &mut Facts) -> Result<()> {
    let bobbers = look.list(&look.at(ITEMS)?, "AllMouseUpgrades")?;
    each_rod(look, |player, mouse, rod| {
        let player = Some(player);
        facts.add(player, Channel::Bait, [bait(look, mouse)?.into()]);
        let rods = look.list(rod, "RodSkins")?;
        for (channel, skins, index) in [
            (Channel::RodSkin, &rods, "_skinIndex"),
            (Channel::BobberSkin, &bobbers, "SelectedBobberSkin"),
        ] {
            // The index is -1 until the computer of the player sent it.
            let index = usize::try_from(rod.get::<i32>(index)?);
            if let Some(skin) = index.ok().and_then(|index| skins.get(index)) {
                let name = look.text(&look.read(*skin)?, "nameId")?;
                facts.add(player, channel, [name.into()]);
            }
        }
        Ok(())
    })
}

/// Reads everyone who has a rod, and only fails after all of them had their turn.
fn each_rod(
    look: &Look,
    mut read: impl FnMut(usize, &Object, &Object) -> Result<()>,
) -> Result<()> {
    let mut rods = Vec::new();
    for rod in look.components(ROD)? {
        let player: Ptr64 = rod.get("_mousePlayer")?;
        rods.push((Addr::from(player), rod));
    }
    look.each(|player, mouse| {
        let rod = rods.iter().find(|(owner, _)| *owner == mouse.at());
        rod.map_or(Ok(()), |(_, rod)| read(player, mouse, rod))
    })
}

/// Returns the fish that a player shows to others.
fn shown(look: &Look, mouse: &Object) -> Result<[Word; 3]> {
    let shown = look.follow(mouse, "ShowOffController")?;
    if !shown.is("ShowingOff.ShowingOff")? {
        return Ok(NO_FISH);
    }
    let kind = kind_at(look, shown.get("ShowingOff.ItemIndex")?)?;
    let size = shown.get("ShowingOff.NormalizedSize")?;
    let is_shiny = shown.is("ShowingOff.Shiny")?;
    kind.map_or(Ok(NO_FISH), |kind| fish(look, kind, size, is_shiny))
}

/// Returns the kind of fish with a number that others know it by, unless there is none.
pub(super) fn kind_at(look: &Look, number: i32) -> Result<Option<Ptr64>> {
    let kinds = look.list(&look.at(ITEMS)?, "AllFish")?;
    let number = usize::try_from(number).ok();
    Ok(number.and_then(|number| kinds.get(number).copied()))
}

/// Returns a fish as [`Channel::Catch`] has it.
fn fish(look: &Look, kind: Ptr64, size: f32, is_shiny: bool) -> Result<[Word; 3]> {
    let kind = look.read(kind)?;
    let length = length(
        kind.get("MinCentimeters")?,
        kind.get("MaxCentimeters")?,
        size,
    );
    let name = look.text(&kind, "id")?;
    Ok([name.into(), length.into(), is_shiny.into()])
}

/// Returns how long a fish is in hundredths of a centimeter, which is as exact as the game shows it.
fn length(shortest: f32, longest: f32, size: f32) -> u32 {
    ((shortest + (longest - shortest) * size) * 100.0).round() as u32
}

fn is_shiny(look: &Look, catch: &Object) -> Result<bool> {
    // The game knows both an empty list and none.
    if catch.get::<Ptr64>("mutationIds")?.is_null() {
        return Ok(false);
    }
    for mutation in look.list(catch, "mutationIds")? {
        if text(look.sbox, mutation.into())? == "shiny" {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Returns the bait of a player, which is empty when they have none.
fn bait(look: &Look, mouse: &Object) -> Result<String> {
    let slots: Ptr64<Dictionary> = look.follow(mouse, "EquipmentManager")?.get("SlotData")?;
    let slots: Dictionary = look.sbox.read(slots)?;
    let slots: Vec<DictionaryEntry> = entries(look.sbox, slots.entries, slots.count)?;
    for slot in slots {
        if !slot.key.is_null() && text(look.sbox, slot.key.into())? == "bait" {
            return look.text(&look.read(slot.value)?, "OccupyingItemId");
        }
    }
    Err(Error::NoObject("there is no slot for bait".to_owned()).into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_length_is_between_the_shortest_and_the_longest_of_its_kind() {
        let sizes = [0.0, 0.5, 1.0].map(|size| length(2.1, 3.9, size));
        assert_eq!(sizes, [210, 300, 390]);
        assert_eq!(length(1.266_593_7, 2.352_245_3, 0.235), 152);
    }
}
