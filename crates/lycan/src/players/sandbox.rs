//! Reads the players of the sandbox gamemode.

use mat::{Addr, Map, Memory, Process, Result};

use super::body::body;
use super::components::Index;
use super::{Sample, read_each};
use crate::game::find;
use crate::types::player::Player;

/// Is the class of a player in the sandbox gamemode, so other gamemodes have none.
pub(super) const PLAYER: &str = "package.facepunch.sandbox!Player";
/// Leads to the active scene, also while the player is dead.
pub(super) const SCENE: &str = "Sandbox.Engine!Sandbox.Engine.GlobalContext.Game.ActiveScene";

/// Reads every player in the sandbox gamemode, and the index of their scene.
pub(super) fn everyone(sbox: &Process, map: &Map) -> Result<(Vec<Sample>, Index)> {
    let class = find(sbox, map, PLAYER)?;
    let local = find(sbox, map, &format!("[{PLAYER}.LocalPlayer]"))?;
    let index = Index::read(sbox, map, SCENE)?;
    let samples = read_each(index.all(sbox, class)?, |at| {
        let player: Player = sbox.read(at)?;
        if Addr::from(player.component.class) != class {
            return Ok(None);
        }
        let body = body(sbox, player.component.game_object, player.controller)?;
        Ok(body.map(|body| Sample {
            name: body.name,
            scene: body.scene,
            network: body.network,
            is_local: at == local,
            position: body.position,
            yaw: body.controller.eye_transform.rotation.yaw(),
            tilt: [0.0; 2],
            mouse: None,
        }))
    })?;
    Ok((samples, index))
}
