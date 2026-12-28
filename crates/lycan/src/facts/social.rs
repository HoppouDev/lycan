//! Tells what people do with and for others, apart from what is over right away.

use lycan_recording::change::Channel;
use mat::Memory;

use super::{Facts, Look, Word, percent};
use crate::error::Result;
use crate::game::find;
use crate::types::guid::Guid;

const EMOTE: &str = "package.pom.mouse_fishing!Sandbox.Gameplay.Tasks.GameTaskStepLoopingAction";
const VOICE: &str = "Sandbox.Engine!Sandbox.Voice";
const CLOCK: &str = "Sandbox.System!Sandbox.RealTime";

/// Is for how many seconds of silence somebody still counts as speaking.
const PAUSE: f64 = 0.5;

/// Reads whose hands are held, and what people do with their cameras.
pub(super) fn read(look: &Look, facts: &mut Facts) -> Result<()> {
    look.each(|player, mouse| {
        let player = Some(player);
        let hands = look.follow(mouse, "HoldHandsDriver")?;
        let other: Guid = hands.get("HeldState.HeldPlayer._a")?;
        let other = match other == Guid::default() {
            true => None,
            false => look.owned_by(other)?,
        };
        let held = match other {
            Some(other) if hands.is("HeldState.WithLeft")? => {
                [Word::Number(1), Word::Player(other)]
            }
            Some(other) => [Word::Number(2), Word::Player(other)],
            None => [Word::Number(0), Word::Number(0)],
        };
        facts.add(player, Channel::HeldHand, held);

        let animation = look.follow(mouse, "PlayerAnimationController")?;
        let mode: i32 = animation.get("PhotoCameraPose")?;
        // The game leaves the last zoom behind when somebody stops.
        let aim = match mode {
            0 => [0; 3],
            _ => [
                animation.get::<f32>("PhotoAimPitch")?.round() as i32,
                animation.get::<f32>("PhotoAimYaw")?.round() as i32,
                percent(animation.get("PhotoModeZoom")?),
            ],
        };
        facts.add(player, Channel::PhotoMode, [mode.into()]);
        facts.add(player, Channel::PhotoAim, aim.map(Word::from));
        Ok(())
    })
}

/// Reads the emotes that last until somebody ends them.
pub(super) fn emotes(look: &Look, facts: &mut Facts) -> Result<()> {
    let mut running = Vec::new();
    // Everybody has all of them, whether they run or not.
    for emote in look.components(EMOTE)? {
        if emote.is("Running")?
            && let Some(player) = look.player_of(&emote)?
        {
            running.push((player, emote.get::<i32>("ActionIndex")?));
        }
    }
    running.sort_unstable();
    look.each(|player, _| {
        let own = running.iter().filter(|(who, _)| *who == player);
        let mut numbers = own.map(|(_, number)| *number);
        // Somebody who sits can also clap.
        let numbers = [(); 3].map(|()| numbers.next().unwrap_or(0));
        facts.add(Some(player), Channel::Emote, numbers.map(Word::from));
        Ok(())
    })
}

/// Reads who speaks.
pub(super) fn voices(look: &Look, facts: &mut Facts) -> Result<()> {
    let clock = |field: &str| -> Result<f64> {
        let at = find(look.sbox, &look.objects.map, &format!("{CLOCK}.{field}"))?;
        Ok(look.sbox.read(at)?)
    };
    let now = clock("nowOffset")? + clock("LastTick")?;
    let mut speaking = Vec::new();
    for voice in look.components(VOICE)? {
        if now - voice.get::<f64>("LastPlayed.time")? < PAUSE {
            speaking.extend(look.player_of(&voice)?);
        }
    }
    look.each(|player, _| {
        let is_speaking = speaking.contains(&player);
        facts.add(Some(player), Channel::Speaking, [is_speaking.into()]);
        Ok(())
    })
}
