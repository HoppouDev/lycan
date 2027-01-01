//! Finds the launchers and rockets of fireworks in Mouse Fishing, and who holds a launcher.

use lycan_recording::motion::{Motion, Setting};
use mat::{Addr, Ptr64};

use super::motions::{FINE, rounded};
use super::things::{Part, Thing, name, own, parts};
use super::{Facts, Look};
use crate::error::Result;
use crate::objects::Object;
use crate::players::world;

const LAUNCHER: &str =
    "package.pom.mouse_fishing!Sandbox.Gameplay.Player.MouseItems.MouseItemFirework";
/// Is the class of all rockets, which the game only lists while they fly.
const ROCKET: &str = "package.pom.mouse_fishing!Sandbox.FX.Firework";
/// Is the class that gives the rockets of players a color.
const TINT: &str = "package.pom.mouse_fishing!Sandbox.FX.RandomParticleTint";

/// Are the names of what a launcher does, by their numbers in the game.
const STATES: [&str; 5] = ["HELD", "AIMING", "PLACING", "PLACED", "LAUNCHED"];
/// Says whether somebody has a launcher.
const HOLDS: &str = "action_firework";
/// Says whether they place it, and is a signal for other things that they do.
pub(super) const PLACES: &str = "action_input_1";
const AIMS: &str = "action_input_2";

/// Reads all launchers and rockets, and what launchers do with the animations of players.
pub(super) fn read(look: &Look, facts: &mut Facts) -> Result<()> {
    let mut holders = Vec::new();
    for launcher in look.components(LAUNCHER)? {
        let state: i32 = launcher.get("State")?;
        let holder: Ptr64 = launcher.get("_animatedPlayer")?;
        if !holder.is_null() {
            holders.push((Addr::from(holder), state));
        }
        let state = usize::try_from(state)
            .ok()
            .and_then(|state| STATES.get(state));
        let state = Motion::Value {
            name: "state".into(),
            value: Setting::Text((*state.unwrap_or(&STATES[0])).into()),
        };
        add(look, facts, &launcher, vec![state])?;
    }
    let tints = parts(look, TINT)?;
    for rocket in look.components(ROCKET)? {
        let motions = color(look, &tints, &rocket)?;
        add(look, facts, &rocket, motions)?;
    }
    look.each(|player, mouse| {
        let held = holders.iter().find(|(holder, _)| *holder == mouse.at());
        let values = poses(held.map(|(_, state)| *state));
        facts.motions.extend(values.map(|value| (player, value)));
        Ok(())
    })
}

/// Returns whether somebody has a launcher, which makes other signals mean something else.
pub(super) fn holds_launcher(facts: &Facts, player: usize) -> bool {
    facts.motions.iter().any(|(holder, motion)| {
        let Motion::Value { name, value } = motion else {
            return false;
        };
        *holder == player && **name == *HOLDS && *value == Setting::Number(1.0)
    })
}

/// Adds a launcher or a rocket where it is, unless it is gone already.
fn add(look: &Look, facts: &mut Facts, part: &Object, mut motions: Vec<Motion>) -> Result<()> {
    let (object, name) = name(look, part)?;
    let Some(place) = world(look.sbox, object)? else {
        return Ok(());
    };
    motions.push(number("size", place.scale.x));
    facts.things.push(Thing {
        name,
        model: None,
        position: place.position,
        turn: place.rotation.into(),
        motions,
    });
    Ok(())
}

/// Returns the color of a rocket, which only those of players have.
fn color(look: &Look, tints: &[Part], rocket: &Object) -> Result<Vec<Motion>> {
    let Some(tint) = own(tints, rocket.get("GameObject")?) else {
        return Ok(Vec::new());
    };
    let Some(first) = look.list(tint, "Targets")?.into_iter().next() else {
        return Ok(Vec::new());
    };
    let color: [f32; 3] = look.read(first)?.get("Tint.r")?;
    let names = ["red", "green", "blue"];
    Ok(names
        .iter()
        .zip(color)
        .map(|(name, part)| number(name, part))
        .collect())
}

/// Returns what the animations of a player follow because of a launcher, which the game only tells its newer ones.
fn poses(state: Option<i32>) -> [Motion; 3] {
    let yes = |is_so: bool| f32::from(u8::from(is_so));
    [
        number(HOLDS, yes(state.is_some())),
        number(PLACES, yes(matches!(state, Some(2 | 3)))),
        number(AIMS, yes(state == Some(1))),
    ]
}

fn number(name: &str, number: f32) -> Motion {
    Motion::Value {
        name: name.into(),
        value: Setting::Number(rounded(number, FINE)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_state_moves_whoever_holds_the_launcher() {
        let numbers = |state: Option<i32>| {
            poses(state).map(|motion| match motion {
                Motion::Value {
                    value: Setting::Number(number),
                    ..
                } => number,
                _ => f32::NAN,
            })
        };
        assert_eq!(numbers(None), [0.0; 3]);
        assert_eq!(numbers(Some(0)), [1.0, 0.0, 0.0]);
        assert_eq!(numbers(Some(1)), [1.0, 0.0, 1.0]);
        // Whoever placed one still gets up for a moment.
        assert_eq!(
            [2, 3].map(|state| numbers(Some(state))),
            [[1.0, 1.0, 0.0]; 2]
        );
    }

    #[test]
    fn only_who_has_a_launcher_places_one() {
        let mut facts = Facts::default();
        facts.motions.extend(poses(None).map(|pose| (0, pose)));
        facts.motions.extend(poses(Some(0)).map(|pose| (1, pose)));
        assert_eq!(
            [0, 1, 2].map(|player| holds_launcher(&facts, player)),
            [false, true, false]
        );
    }
}
