//! Tells why the game can't be read.

use thiserror::Error;

/// Is what reading the game returns.
pub(crate) type Result<T> = std::result::Result<T, Error>;

/// Tells why the game can't be read.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum Error {
    /// Means that its memory can't be read, or has something else there now.
    #[error(transparent)]
    Memory(#[from] mat::Error),
    /// Means that this program does not know the classes of the game any more.
    #[error("a game update moved {field}, so crates/lycan/src/types is out of date")]
    Moved {
        /// Is the C# name of a field that is somewhere else now.
        field: &'static str,
    },
    /// Means that there is nobody whose classes could be checked.
    #[error("no player to check the layout with")]
    Nobody,
}
