//! Reads what the players of every game have.

use glam::Vec3;
use mat::{Memory, Process, Ptr64, Result};

use crate::game::text;
use crate::types::component::Component;
use crate::types::game_object::GameObject;
use crate::types::game_transform::GameTransform;
use crate::types::network_object::NetworkObject;
use crate::types::player_controller::PlayerController;
use crate::types::transform::Transform;

/// Holds what the players of every game have.
pub(super) struct Body {
    pub(super) name: String,
    pub(super) scene: String,
    pub(super) network: Ptr64<NetworkObject>,
    pub(super) position: Vec3,
    pub(super) controller: PlayerController,
}

/// Reads the body of a player, or nothing when a part of it moved in memory meanwhile.
pub(super) fn body(
    sbox: &Process,
    component: Component,
    controller: Ptr64<PlayerController>,
) -> Result<Option<Body>> {
    let controller: PlayerController = sbox.read(controller)?;
    let object = component.game_object;
    let owner = controller.component.game_object;
    if owner != object {
        return Ok(None);
    }
    let Some(place) = world(sbox, object)? else {
        return Ok(None);
    };
    let object: GameObject = sbox.read(object)?;
    let scene: GameObject = sbox.read(object.scene)?;
    Ok(Some(Body {
        name: text(sbox, object.name.into())?,
        scene: text(sbox, scene.name.into())?,
        network: object.net,
        position: place.position,
        controller,
    }))
}

/// Returns where an object is in the world, or nothing when a part of it moved in memory meanwhile.
pub(super) fn world(sbox: &Process, mut at: Ptr64<GameObject>) -> Result<Option<Transform>> {
    let mut place = Transform::IDENTITY;
    // Sitting in a seat parents the player to it, so every parent counts.
    while !at.is_null() {
        let object: GameObject = sbox.read(at)?;
        let transform: GameTransform = sbox.read(object.game_transform)?;
        if transform.game_object != at {
            return Ok(None);
        }
        place = transform.interpolated_local.apply(&place);
        at = object.parent;
    }
    Ok(Some(place))
}
