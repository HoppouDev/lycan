//! Compares the structs that mirror the game's classes with the running game.

use std::error::Error;

use mat::bytemuck::Pod;
use mat::{Addr, Map, Process, inspect};

/// Mirrors a class of the game.
pub(crate) trait Mirror: Pod {
    /// Lists the C# names of some fields, the last one included, with where the struct has them.
    const FIELDS: &[(&str, usize)];
}

/// Checks that the fields of the object at `at` are where `T` has them.
///
/// # Errors
///
/// Fails when a game update moved a field, or when the game can't be read.
pub(crate) fn check<T: Mirror>(sbox: &Process, map: &Map, at: Addr) -> Result<(), Box<dyn Error>> {
    let rows = inspect(sbox, map, &[at], size_of::<T>())?;
    for &(field, offset) in T::FIELDS {
        let row = rows.iter().find(|row| row.name.as_deref() == Some(field));
        if row.is_none_or(|row| row.offset != offset as u64) {
            return Err(format!(
                "a game update moved {field}, so crates/lycan/src/types is out of date"
            )
            .into());
        }
    }
    Ok(())
}
