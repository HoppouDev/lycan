//! Finds the players in the running game and reads where they are and which way they face.
//!
//! It knows the sandbox gamemode and Mouse Fishing.

use std::error::Error;

use glam::Vec3;
use mat::{Addr, Map, Memory, Process, Ptr64, Result};

use crate::game::{entries, find, text};
use crate::types::collections::{
    Dictionary, DictionaryEntry, HashSet, HashSetEntry, HashSetEx, RuntimeType,
};
use crate::types::mirror::check;
use crate::types::network::NetworkObject;
use crate::types::sandbox::{Component, GameObject, GameTransform, Player, PlayerController};
use crate::types::transform::Transform;

/// Is the class of a player in the sandbox gamemode, so other gamemodes have none.
const PLAYER: &str = "package.facepunch.sandbox!Player";
/// Leads to the local player of Mouse Fishing, and is null while no game is played.
const LOCAL_MOUSE: &str = "package.pom.mouse_fishing!Sandbox.Movement.MousePlayer.localInstance";
/// Leads to the active scene, also while the player is dead.
const SCENE: &str = "Sandbox.Engine!Sandbox.Engine.GlobalContext.Game.ActiveScene";

/// Holds where a player is and which way they face at one moment.
#[derive(Debug)]
pub struct Sample {
    /// Is what the player calls themself.
    pub name: String,
    /// Is the map that is loaded.
    pub scene: String,
    /// Tells whether this is the player at this computer.
    pub is_local: bool,
    /// Is at the player's feet, in the world.
    pub position: Vec3,
    /// Is in degrees from -180 to 180, with 0 along +x and 90 along +y.
    ///
    /// Mouse Fishing only shares where the bodies of other players face, not where they look.
    pub yaw: f32,
    /// Leads to the connection of the player, and is null when nobody else can join.
    pub(crate) network: Ptr64<NetworkObject>,
}

/// Reads the players as they are now, and none while nobody is alive.
///
/// # Errors
///
/// Fails while no known game is played, or for good once s&box is gone.
pub(crate) fn read(sbox: &Process, map: &Map) -> Result<Vec<Sample>> {
    match everyone_in_sandbox(sbox, map) {
        Err(e) if e.is_fatal() => Err(e),
        Ok(samples) if !samples.is_empty() => Ok(samples),
        _ => everyone_in_mouse_fishing(sbox, map),
    }
}

/// Reads every player in the sandbox gamemode.
fn everyone_in_sandbox(sbox: &Process, map: &Map) -> Result<Vec<Sample>> {
    let class = find(sbox, map, PLAYER)?;
    let local = find(sbox, map, &format!("[{PLAYER}.LocalPlayer]"))?;
    read_each(addresses(sbox, map, SCENE, class)?, |at| {
        let player: Player = sbox.read(at)?;
        if Addr::from(player.component.class) != class {
            return Ok(None);
        }
        let body = body(sbox, player.component, player.controller)?;
        Ok(body.map(|body| Sample {
            name: body.name,
            scene: body.scene,
            network: body.network,
            is_local: at == local,
            position: body.position,
            yaw: body.controller.eye_transform.rotation.yaw(),
        }))
    })
}

/// Reads every player in Mouse Fishing.
fn everyone_in_mouse_fishing(sbox: &Process, map: &Map) -> Result<Vec<Sample>> {
    let local = find(sbox, map, &format!("[{}]", LOCAL_MOUSE))?;
    if local == Addr::default() {
        return Ok(Vec::new());
    }
    // Updates move the fields of this class often, so the local player tells where they are.
    let offset = |field| -> Result<u64> {
        let at = find(sbox, map, &format!("{}.{field}", LOCAL_MOUSE))?;
        Ok(at - local)
    };
    let controller = offset("PlayerController")?;
    let model = offset("ModelRotationRoot")?;
    let view = mouse_yaw(sbox, map)?;
    let class = sbox.read_ptr(local)?;
    read_each(addresses(sbox, map, &mouse_scene(), class)?, |at| {
        let component: Component = sbox.read(at)?;
        let Some(body) = body(sbox, component, sbox.read(at + controller)?)? else {
            return Ok(None);
        };
        let Some(model) = world(sbox, sbox.read(at + model)?)? else {
            return Ok(None);
        };
        let is_local = at == local;
        Ok(Some(Sample {
            name: body.name,
            scene: body.scene,
            network: body.network,
            is_local,
            position: body.position,
            yaw: if is_local { view } else { model.rotation.yaw() },
        }))
    })
}

/// Reads the player at each address, without those that left or moved in memory meanwhile.
fn read_each(
    addresses: Vec<Addr>,
    read: impl Fn(Addr) -> Result<Option<Sample>>,
) -> Result<Vec<Sample>> {
    let mut samples = Vec::with_capacity(addresses.len());
    for at in addresses {
        match read(at) {
            Ok(sample) => samples.extend(sample),
            Err(e) if e.is_fatal() => return Err(e),
            Err(_) => {}
        }
    }
    Ok(samples)
}

/// Returns which way the local player in Mouse Fishing looks, as [`Sample::yaw`] has it.
// The game turns its own camera, and the engine's eye keeps the angles it started with.
fn mouse_yaw(sbox: &Process, map: &Map) -> Result<f32> {
    let path = format!("{}.CameraController.yaw", LOCAL_MOUSE);
    let yaw: f32 = sbox.read(find(sbox, map, &path)?)?;
    // The game keeps counting when the camera turns past a full circle.
    Ok((yaw + 180.0).rem_euclid(360.0) - 180.0)
}

/// Checks that this program still knows the layout of everything that [`read`] reads.
///
/// # Errors
///
/// Fails when a game update moved a field, or when there is no player to check it with.
pub(crate) fn check_layout(sbox: &Process, map: &Map) -> Result<(), Box<dyn Error>> {
    let mouse = find(sbox, map, &format!("[{}]", LOCAL_MOUSE)).unwrap_or_default();
    let is_mouse = mouse != Addr::default();
    let class = match is_mouse {
        true => sbox.read_ptr(mouse)?,
        false => find(sbox, map, PLAYER)?,
    };
    let scene = match is_mouse {
        true => mouse_scene(),
        false => SCENE.to_owned(),
    };
    let index = find(sbox, map, &format!("[{scene}.objectIndex]"))?;
    check::<Dictionary>(sbox, map, index)?;
    let entry = entry_of(sbox, map, &scene, class)?.ok_or("no player to check the layout with")?;
    check::<RuntimeType>(sbox, map, entry.key.into())?;
    check::<HashSetEx>(sbox, map, entry.value.into())?;
    let set: HashSetEx = sbox.read(entry.value)?;
    check::<HashSet>(sbox, map, set.hash_set.into())?;

    if is_mouse {
        let controller = format!("[{}.PlayerController]", LOCAL_MOUSE);
        let controller = find(sbox, map, &controller)?;
        return check_parts(sbox, map, sbox.read(mouse)?, Ptr64::new(controller.get()));
    }
    let players = addresses(sbox, map, &scene, class)?;
    let &at = players
        .first()
        .ok_or("no player to check the layout with")?;
    check::<Player>(sbox, map, at)?;
    let player: Player = sbox.read(at)?;
    check_parts(sbox, map, player.component, player.controller)
}

/// Checks the layout of what every player in s&box has.
fn check_parts(
    sbox: &Process,
    map: &Map,
    component: Component,
    controller: Ptr64<PlayerController>,
) -> Result<(), Box<dyn Error>> {
    check::<PlayerController>(sbox, map, controller.into())?;
    let object = component.game_object;
    check::<GameObject>(sbox, map, object.into())?;
    let object: GameObject = sbox.read(object)?;
    check::<GameTransform>(sbox, map, object.game_transform.into())
}

/// Leads to the scene the local player is in, while a game can make another one active for a moment.
fn mouse_scene() -> String {
    format!("{}.GameObject.Scene", LOCAL_MOUSE)
}

/// Returns what the index of components in `scene` has for `class`.
fn entry_of(
    sbox: &Process,
    map: &Map,
    scene: &str,
    class: Addr,
) -> Result<Option<DictionaryEntry>> {
    let index: Dictionary = sbox.read(find(sbox, map, &format!("[{scene}.objectIndex]"))?)?;
    let entries: Vec<DictionaryEntry> = entries(sbox, index.entries, index.count)?;
    for entry in entries.into_iter().filter(|entry| !entry.key.is_null()) {
        let key: RuntimeType = sbox.read(entry.key)?;
        if Addr::from(key.handle) == class {
            return Ok(Some(entry));
        }
    }
    Ok(None)
}

/// Returns where the live components of `class` are.
fn addresses(sbox: &Process, map: &Map, scene: &str, class: Addr) -> Result<Vec<Addr>> {
    let Some(entry) = entry_of(sbox, map, scene, class)? else {
        return Ok(Vec::new());
    };
    let set: HashSetEx = sbox.read(entry.value)?;
    let set: HashSet = sbox.read(set.hash_set)?;
    let entries: Vec<HashSetEntry> = entries(sbox, set.entries, set.count)?;
    Ok(entries
        .into_iter()
        .filter(|entry| !entry.value.is_null())
        .map(|entry| entry.value.into())
        .collect())
}

/// Holds what the players of every game have.
struct Body {
    name: String,
    scene: String,
    network: Ptr64<NetworkObject>,
    position: Vec3,
    controller: PlayerController,
}

/// Reads the body of a player, or nothing when a part of it moved in memory meanwhile.
fn body(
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
fn world(sbox: &Process, mut at: Ptr64<GameObject>) -> Result<Option<Transform>> {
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

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Returns a player on a map.
    pub(crate) fn sample(name: &str, scene: &str) -> Sample {
        Sample {
            name: name.to_owned(),
            scene: scene.to_owned(),
            is_local: false,
            position: Vec3::new(1.0, 2.0, 3.0),
            yaw: -90.0,
            network: Ptr64::new(0),
        }
    }
}
