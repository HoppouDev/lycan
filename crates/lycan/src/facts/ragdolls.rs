//! Reads how the limbs of everyone lie who is a ragdoll in Mouse Fishing.

use glam::{Quat, Vec3};
use lycan_recording::motion::{HIPS, Motion, RAGDOLL, Setting};
use mat::{Addr, Memory, Ptr64};

use super::{Facts, Look};
use crate::error::Result;
use crate::game::{entries, text};
use crate::objects::Object;
use crate::types::dictionary::{Dictionary, DictionaryEntry};
use crate::types::game_object::GameObject;
use crate::types::game_transform::GameTransform;

/// Is the flag of bones that physics moves, whose places are those in the world.
const ABSOLUTE: i32 = 4096;
/// Is how many steps a part of a rotation has, because smaller changes can't be seen.
const STEPS: f32 = 1024.0;
/// Counts the steps in an inch for the same reason.
const TENTHS: f32 = 10.0;

/// Reads who is a ragdoll, and where all of their limbs are.
pub(super) fn read(look: &Look, facts: &mut Facts) -> Result<()> {
    look.each(|player, mouse| {
        let animation = look.follow(mouse, "PlayerAnimationController")?;
        let limbs = match animation.is("Ragdolled")? {
            true => limbs(look, &look.follow(&animation, "PlayerModel")?)?,
            false => Vec::new(),
        };
        // It counts from when the limbs are known, and half of a ragdoll would look torn.
        let falls = Motion::Value {
            name: RAGDOLL.into(),
            value: Setting::Number(f32::from(u8::from(!limbs.is_empty()))),
        };
        let all = limbs.into_iter().chain([falls]);
        facts.motions.extend(all.map(|motion| (player, motion)));
        Ok(())
    })
}

/// Returns how each limb of a model is turned and where its hips are, or nothing without hips.
fn limbs(look: &Look, model: &Object) -> Result<Vec<Motion>> {
    let bones: Ptr64<Dictionary> = model.get("boneToGameObject")?;
    let bones: Dictionary = look.sbox.read(bones)?;
    let bones: Vec<DictionaryEntry> = entries(look.sbox, bones.entries, bones.count)?;
    let mut found = Vec::new();
    let mut hips = None;
    for bone in bones.iter().filter(|bone| !bone.value.is_null()) {
        let object: GameObject = look.sbox.read(Addr::from(bone.value))?;
        if object.flags & ABSOLUTE == 0 {
            continue;
        }
        let place: GameTransform = look.sbox.read(object.game_transform)?;
        let place = place.interpolated_local;
        let name = text(look.sbox, object.name.into())?;
        if name == HIPS {
            hips = Some(place.position);
        }
        found.push(Motion::Limb {
            bone: name.into(),
            turn: rounded(place.rotation.into()),
        });
    }
    let Some(hips) = hips.filter(|hips: &Vec3| hips.is_finite()) else {
        return Ok(Vec::new());
    };
    found.push(Motion::Hips((hips * TENTHS).round() / TENTHS));
    Ok(found)
}

/// Returns a rotation in whole steps, so that a ragdoll that only trembles stays as it is.
fn rounded(turn: Quat) -> Quat {
    // Both signs are the same rotation, and only one of them gets rounded.
    let turn = if turn.w < 0.0 { -turn } else { turn };
    Quat::from_array(turn.to_array().map(|part| (part * STEPS).round() / STEPS))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_limb_that_trembles_stays_as_it_is() {
        let turn = Quat::from_rotation_z(0.8);
        assert_eq!(rounded(turn), rounded(-turn));
        assert_eq!(rounded(turn), rounded(Quat::from_rotation_z(0.800_1)));
        assert!(rounded(turn).normalize().angle_between(turn) < 0.003);
        assert_ne!(rounded(turn), rounded(Quat::from_rotation_z(0.81)));
    }
}
