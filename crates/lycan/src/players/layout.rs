//! Checks that the classes of the game are still as this program knows them.

use mat::{Addr, Map, Memory, Process, Ptr64};

use super::components::{addresses, entry_of};
use super::mouse::{self, LOCAL};
use super::sandbox::{PLAYER, SCENE};
use crate::error::{Error, Result};
use crate::game::find;
use crate::types::component::Component;
use crate::types::dictionary::Dictionary;
use crate::types::game_object::GameObject;
use crate::types::game_transform::GameTransform;
use crate::types::hash_set::{HashSet, HashSetEx};
use crate::types::mirror::check;
use crate::types::player::Player;
use crate::types::player_controller::PlayerController;
use crate::types::runtime_type::RuntimeType;

/// Checks that this program still knows the layout of everything that [`read`](super::read) reads.
///
/// # Errors
///
/// Fails when a game update moved a field, or when there is no player to check it with.
pub(crate) fn check_layout(sbox: &Process, map: &Map) -> Result<()> {
    let mouse = find(sbox, map, &format!("[{LOCAL}]")).unwrap_or_default();
    let is_mouse = mouse != Addr::default();
    let class = match is_mouse {
        true => sbox.read_ptr(mouse)?,
        false => find(sbox, map, PLAYER)?,
    };
    let scene = match is_mouse {
        true => mouse::scene(),
        false => SCENE.to_owned(),
    };
    let index = find(sbox, map, &format!("[{scene}.objectIndex]"))?;
    check::<Dictionary>(sbox, map, index)?;
    let entry = entry_of(sbox, map, &scene, class)?.ok_or(Error::Nobody)?;
    check::<RuntimeType>(sbox, map, entry.key.into())?;
    check::<HashSetEx>(sbox, map, entry.value.into())?;
    let set: HashSetEx = sbox.read(entry.value)?;
    check::<HashSet>(sbox, map, set.hash_set.into())?;

    if is_mouse {
        let controller = format!("[{LOCAL}.PlayerController]");
        let controller = find(sbox, map, &controller)?;
        return check_parts(sbox, map, sbox.read(mouse)?, Ptr64::new(controller.get()));
    }
    let players = addresses(sbox, map, &scene, class)?;
    let &at = players.first().ok_or(Error::Nobody)?;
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
) -> Result<()> {
    check::<PlayerController>(sbox, map, controller.into())?;
    let object = component.game_object;
    check::<GameObject>(sbox, map, object.into())?;
    let object: GameObject = sbox.read(object)?;
    check::<GameTransform>(sbox, map, object.game_transform.into())
}
