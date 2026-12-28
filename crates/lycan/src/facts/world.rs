//! Tells what the weather is like, and how a raid goes.

use lycan_recording::change::Channel;
use mat::Ptr64;

use super::{Facts, Look, Word, fishing};
use crate::error::Result;
use crate::objects::Object;
use crate::server::owners;
use crate::types::participant::Participant;

const WEATHER: &str =
    "[package.pom.mouse_fishing!Sandbox.EnvironmentSystems.Weather.WeatherManager.instance]";
const EVENTS: &str =
    "[package.pom.mouse_fishing!Sandbox.Gameplay.MouseEvents.MouseEventScheduler.instance]";

/// Is the first state in which a raid has a fish.
const STARTED: i32 = 2;
/// Is the first state in which it is known how a raid ends.
const ENDING: i32 = 3;

/// Reads the weather.
pub(super) fn weather(look: &Look, facts: &mut Facts) -> Result<()> {
    let manager = look.at(WEATHER)?;
    let kinds = look.list(&manager, "Weather")?;
    let current = usize::try_from(manager.get::<i32>("CurrentWeather")?);
    if let Some(kind) = current.ok().and_then(|current| kinds.get(current)) {
        let name = look.text(&look.read(*kind)?, "Name")?;
        facts.add(None, Channel::Weather, [name.into()]);
    }
    Ok(())
}

/// Reads the raid and who takes part in it.
pub(super) fn raid(look: &Look, facts: &mut Facts) -> Result<()> {
    let event: Ptr64 = look.at(EVENTS)?.get("CurrentEvent")?;
    let mut raid = [0.into(), 0.into(), String::new().into()];
    let mut scores = Vec::new();
    if !event.is_null() {
        let event = look.read(event)?;
        raid = state(look, &event)?;
        let list = look.follow(&look.follow(&event, "Participants")?, "_list")?;
        let count: i32 = list.get("_size")?;
        // An empty array has no items to check.
        if count > 0 {
            let owners = owners(look.sbox, &look.objects.map, look.samples)?;
            for participant in look.items::<Participant>(list.get("_items")?, count)? {
                let player = owners.iter().position(|owner| *owner == participant.player);
                scores.extend(player.map(|player| (player, participant.score.round() as i32)));
            }
        }
    }
    facts.add(None, Channel::Raid, raid);
    look.each(|player, _| {
        let own = scores.iter().find(|(who, _)| *who == player);
        let score = own.map_or([0, 0], |(_, score)| [1, *score]);
        facts.add(Some(player), Channel::RaidScore, score.map(Word::from));
        Ok(())
    })
}

/// Returns how far a raid is, as [`Channel::Raid`] has it.
fn state(look: &Look, event: &Object) -> Result<[Word; 3]> {
    let state: i32 = event.get("EventState")?;
    // Until it ends, the game already has a raid as canceled.
    let end = match state >= ENDING {
        true => event.get::<i32>("EndType")? + 1,
        false => 0,
    };
    let mut name = String::new();
    // Before that, the game still has the fish of the last raid.
    if state >= STARTED {
        let logic = look.list(event, "_eventLogic")?;
        if let Some(logic) = logic.first() {
            let kind = fishing::kind_at(look, look.read(*logic)?.get("ActiveFishId")?)?;
            if let Some(kind) = kind {
                name = look.text(&look.read(kind)?, "id")?;
            }
        }
    }
    Ok([state.into(), end.into(), name.into()])
}
