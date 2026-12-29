//! Reads the players of Mouse Fishing.

use mat::{Addr, Memory, Process, Result};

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
        Ok(Some(Sample {
            name: body.name,
            scene: body.scene,
            network: body.network,
            is_local: at == local,
            position: body.position,
            yaw: model.rotation.yaw(),
            tilt: model.rotation.tilt(),
            mouse: Some(mouse),
        }))
    })?;
    Ok((samples, index))
}

/// Leads to the scene the local player is in, while a game can make another one active for a moment.
pub(super) fn scene() -> String {
    format!("{LOCAL}.GameObject.Scene")
}
