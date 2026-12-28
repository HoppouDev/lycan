//! Finds things in the running game by the names in its source.

use mat::bytemuck::AnyBitPattern;
use mat::{Addr, Expr, Map, Memory, Process, Ptr64, Result};

/// Is the name of the process.
pub(crate) const GAME: &str = "sbox";

/// Is where the UTF-16 text of a .NET string starts, behind its class and length.
const STRING_TEXT: u64 = 12;
/// Is where the items of a .NET array start, behind its class and length.
pub(crate) const ARRAY_ITEMS: u64 = 0x10;
/// Limits how much is read when the game replaces a name meanwhile.
const NAME_MAX: usize = 256;
/// Limits how much is read when the game replaces a list meanwhile and its length is garbage.
const ENTRIES_MAX: i32 = 0x1_0000;

/// Returns the address that `path` leads to.
///
/// # Errors
///
/// Fails when something on the way is missing or null, or for good once s&box is gone.
pub(crate) fn find(sbox: &Process, map: &Map, path: &str) -> Result<Addr> {
    Ok(path.parse::<Expr>()?.resolve(sbox, map)?.at)
}

/// Returns the text of the .NET string at `at`.
///
/// # Errors
///
/// Fails when the string is null or was moved, or for good once s&box is gone.
pub(crate) fn text(sbox: &Process, at: Addr) -> Result<String> {
    sbox.read_wide_text(at + STRING_TEXT, NAME_MAX)
}

/// Returns the first `count` entries of the .NET array at `array`.
///
/// # Errors
///
/// Fails when the array is null or was moved, or for good once s&box is gone.
pub(crate) fn entries<T: AnyBitPattern>(
    sbox: &Process,
    array: Ptr64,
    count: i32,
) -> Result<Vec<T>> {
    let count = count.clamp(0, ENTRIES_MAX) as usize;
    sbox.read_vec(Addr::from(array) + ARRAY_ITEMS, count)
}
