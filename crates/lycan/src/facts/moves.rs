//! Tells how everyone moves, which their places alone don't show.

use lycan_recording::change::Channel;
use mat::{Addr, Memory, Ptr64};

use super::{Facts, Look, Word, stored};
use crate::error::Result;
use crate::game::text;
use crate::objects::Object;
use crate::things::{self, DUCK, SNAIL};
use crate::types::game_object::GameObject;
use crate::types::guid::Guid;

const SWING: &str = "package.pom.mouse_fishing!Sandbox.Gameplay.Entities.Swing.SwingSeat";
const DANDELION: &str = "package.pom.mouse_fishing!Sandbox.Movement.Dandelion.Dandelion";

/// Is how exact the direction of the input is in degrees, because a finer one changes all the time.
const STEP: f32 = 5.0;

/// Reads what each player does on their own.
pub(super) fn read(look: &Look, facts: &mut Facts) -> Result<()> {
    look.each(|player, mouse| {
        let player = Some(player);
        let moves = look.follow(mouse, "MoveModeDefault")?;
        let animation = look.follow(mouse, "PlayerAnimationController")?;
        for (channel, object, field) in [
            (Channel::Ground, &moves, "AnimatorOnGround"),
            (Channel::Slide, &moves, "SlideFXActive"),
            (Channel::Scramble, &moves, "_animatorScampering"),
            (Channel::Push, &animation, "AnimatorPushing"),
            (Channel::Ragdoll, &animation, "Ragdolled"),
        ] {
            facts.add(player, channel, [object.is(field)?.into()]);
        }

        let controller = look.follow(mouse, "PlayerController")?;
        let [x, y] = controller.get("WishVelocity._vec.X")?;
        let strength = percent(moves.get("InputMagnitude")?);
        // Without input the player still slows down, which has a direction too.
        let direction = if strength == 0 { 0 } else { direction(x, y) };
        facts.add(player, Channel::Input, [direction.into(), strength.into()]);

        // The game leaves the last input behind when somebody stops climbing.
        let [up, left] = match animation.is("AnimatorClimbing")? {
            true => [animation.get("InputX")?, animation.get("InputY")?],
            false => [0.0; 2],
        };
        let input = [percent(-left).into(), percent(up).into()];
        facts.add(player, Channel::ClimbInput, input);

        let ride = ride(look, &moves)?;
        facts.add(player, Channel::Ride, ride);
        let [in_water] = stored::read(look, &animation, ["in_water"])?;
        // Nobody has this value before their first swim.
        let is_swimming = in_water.is_some_and(|value| value != 0);
        facts.add(player, Channel::Swim, [is_swimming.into()]);
        Ok(())
    })
}

/// Reads who is on a swing, and who flies with a dandelion.
pub(super) fn carried(look: &Look, facts: &mut Facts) -> Result<()> {
    let mut swinging = Vec::new();
    for seat in look.components(SWING)? {
        let seat = look.follow(&seat, "ConnectedEntity")?;
        let user: Guid = seat.get("User._a")?;
        if user != Guid::default() {
            swinging.extend(look.owned_by(user)?);
        }
    }
    let mut flying = Vec::new();
    for dandelion in look.components(DANDELION)? {
        let player: Ptr64 = dandelion.get("_targetMousePlayer")?;
        flying.push(Addr::from(player));
    }
    look.each(|player, mouse| {
        let is_swinging = swinging.contains(&player);
        facts.add(Some(player), Channel::Swing, [is_swinging.into()]);
        let is_flying = flying.contains(&mouse.at());
        facts.add(Some(player), Channel::Dandelion, [is_flying.into()]);
        Ok(())
    })
}

/// Returns how a player rides, and the name of what they ride on.
fn ride(look: &Look, moves: &Object) -> Result<[Word; 2]> {
    let mode: i32 = moves.get("NetPlatformMode")?;
    let platform: Ptr64 = moves.get("NetPlatform")?;
    if mode == 0 || platform.is_null() {
        return Ok([Word::Number(0), Word::Number(0)]);
    }
    let first: Ptr64<GameObject> = look.read(platform)?.get("GameObject")?;
    // The platform is a part of the animal, and its own name says nothing.
    let mut animals = Vec::new();
    for (kind, class) in [("duck", DUCK), ("snail", SNAIL)] {
        for animal in look.components(class)? {
            animals.push((kind, animal.get("GameObject")?));
        }
    }
    let mut at = first;
    while !at.is_null() {
        if let Some((kind, animal)) = animals.iter().find(|(_, animal)| *animal == at) {
            let name = things::name(look.sbox, kind, *animal)?;
            return Ok([mode.into(), name.into()]);
        }
        at = look.sbox.read::<GameObject>(at)?.parent;
    }
    let first: GameObject = look.sbox.read(first)?;
    let name = text(look.sbox, first.name.into())?;
    Ok([mode.into(), name.into()])
}

/// Returns the direction of a way along the ground in whole steps, from above -180 to 180 degrees.
fn direction(x: f32, y: f32) -> i32 {
    let degrees = ((y.atan2(x).to_degrees() / STEP).round() * STEP) as i32;
    if degrees == -180 { 180 } else { degrees }
}

/// Returns a part of a whole in percent.
fn percent(part: f32) -> i32 {
    (part * 100.0).round() as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_direction_has_few_values_and_only_one_for_each() {
        let ways = [(1.0, 0.0), (0.0, 2.0), (0.0, -2.0), (100.0, 4.0)];
        assert_eq!(ways.map(|(x, y)| direction(x, y)), [0, 90, -90, 0]);
        let behind = [(-1.0, 0.0), (-1.0, -0.0), (-1.0, 0.01), (-1.0, -0.01)];
        assert_eq!(behind.map(|(x, y)| direction(x, y)), [180; 4]);
    }
}
