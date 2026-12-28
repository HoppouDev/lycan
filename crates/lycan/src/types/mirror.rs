//! Compares the structs that mirror the game's classes with the running game.

use mat::bytemuck::Pod;
use mat::{Addr, Map, Process, inspect};

use crate::error::{Error, Result};
use crate::game::ARRAY_ITEMS;

/// Mirrors a class of the game, or what an array has in each place.
pub(crate) trait Mirror: Pod {
    /// Lists the C# names of some fields, the last one included, with where the struct has them.
    const FIELDS: &[(&str, usize)];
}

/// Checks that the fields of the object at `at` are where `T` has them.
///
/// # Errors
///
/// Fails when a game update moved a field, or when the game can't be read.
pub(crate) fn check<T: Mirror>(sbox: &Process, map: &Map, at: Addr) -> Result<()> {
    let rows = inspect(sbox, map, &[at], size_of::<T>())?;
    for &(field, offset) in T::FIELDS {
        let row = rows.iter().find(|row| row.name.as_deref() == Some(field));
        if row.is_none_or(|row| row.offset != offset as u64) {
            return Err(Error::Moved { field });
        }
    }
    Ok(())
}

/// Checks that the array at `array` has items like `T` one after another.
///
/// # Errors
///
/// Fails when a game update moved a field, or when the game can't be read.
pub(crate) fn check_items<T: Mirror>(sbox: &Process, map: &Map, array: Addr) -> Result<()> {
    let start = ARRAY_ITEMS as usize;
    // A part of an item only gets a row when something follows it, so this reads a third one.
    let rows = inspect(sbox, map, &[array], start + 3 * size_of::<T>())?;
    for &(field, offset) in T::FIELDS {
        // The second item shows how long each of them is.
        for item in 0..2 {
            let name = format!("[{item}].{field}");
            let place = start + item * size_of::<T>() + offset;
            let row = rows.iter().find(|row| row.name.as_ref() == Some(&name));
            if row.is_none_or(|row| row.offset != place as u64) {
                return Err(Error::Moved { field });
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use mat::{Expr, Memory};

    use super::*;
    use crate::game::GAME;
    use crate::types::game_object::GameObject;
    use crate::types::game_transform::GameTransform;
    use crate::types::player::Player;
    use crate::types::player_controller::PlayerController;

    /// Finds the game and the player in it.
    fn game() -> (Process, Map, Addr) {
        let sbox = Process::find(GAME).unwrap();
        let local: Expr = "[package.facepunch.sandbox!Player.LocalPlayer]"
            .parse()
            .unwrap();
        // Old copies of the gamemode have no player, and each map picks a copy at random.
        let (map, at) = (0..50)
            .find_map(|_| {
                let map = sbox.map().unwrap();
                let at = local.resolve(&sbox, &map).ok()?.at;
                (at != Addr::default()).then_some((map, at))
            })
            .expect("the player should have spawned");
        (sbox, map, at)
    }

    #[test]
    #[ignore = "needs s&box running with a player in the sandbox gamemode"]
    fn structs_match_the_running_game() {
        let (sbox, map, at) = game();
        check::<Player>(&sbox, &map, at).unwrap();
        let player: Player = sbox.read(at).unwrap();
        assert!((0.0..=player.max_health).contains(&player.health));

        let at = player.component.game_object;
        check::<GameObject>(&sbox, &map, at.into()).unwrap();
        let object: GameObject = sbox.read(at).unwrap();
        assert!(!object.parent.is_null());

        check::<GameTransform>(&sbox, &map, object.game_transform.into()).unwrap();
        let transform: GameTransform = sbox.read(object.game_transform).unwrap();
        assert_eq!(transform.game_object, at);

        check::<PlayerController>(&sbox, &map, player.controller.into()).unwrap();
        let controller: PlayerController = sbox.read(player.controller).unwrap();
        let owner = controller.component.game_object;
        assert_eq!(owner, at);
    }
}
