//! Reads the players of Mouse Fishing.

use mat::{Addr, Map, Memory, Process, Result};

use super::body::{body, world};
use super::components::Index;
use super::{Sample, read_each};
use crate::game::find;
use crate::objects::Objects;

/// Leads to the local player, and is null while no game is played.
pub(super) const LOCAL: &str =
    "package.pom.mouse_fishing!Sandbox.Movement.MousePlayer.localInstance";

/// Reads every player in Mouse Fishing, and the index of their scene.
pub(super) fn everyone(sbox: &Process, objects: &Objects) -> Result<(Vec<Sample>, Index)> {
    let map = &objects.map;
    let local = find(sbox, map, &format!("[{LOCAL}]"))?;
    if local == Addr::default() {
        return Ok(Default::default());
    }
    let view = yaw(sbox, map)?;
    let class = sbox.read_ptr(local)?;
    let index = Index::read(sbox, map, &scene())?;
    let samples = read_each(index.all(sbox, class)?, |at| {
        let mouse = objects.read(sbox, at)?;
        let Some(body) = body(
            sbox,
            mouse.get("GameObject")?,
            mouse.get("PlayerController")?,
        )?
        else {
            return Ok(None);
        };
        let Some(model) = world(sbox, mouse.get("ModelRotationRoot")?)? else {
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
            mouse: Some(mouse),
        }))
    })?;
    Ok((samples, index))
}

/// Leads to the scene the local player is in, while a game can make another one active for a moment.
pub(super) fn scene() -> String {
    format!("{LOCAL}.GameObject.Scene")
}

/// Returns which way the local player looks, as [`Sample::yaw`] has it.
///
/// The game turns its own camera, and the engine's eye keeps the angles it started with.
fn yaw(sbox: &Process, map: &Map) -> Result<f32> {
    let path = format!("{LOCAL}.CameraController.yaw");
    let yaw: f32 = sbox.read(find(sbox, map, &path)?)?;
    // The game keeps counting when the camera turns past a full circle.
    Ok((yaw + 180.0).rem_euclid(360.0) - 180.0)
}
