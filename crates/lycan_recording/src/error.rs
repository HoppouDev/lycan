//! Tells why a recording can't be used.

use std::io;

use thiserror::Error;

/// Tells what is wrong with a recording.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum Error {
    /// Means that a file can't be read.
    #[error(transparent)]
    Read(#[from] io::Error),
    /// Means that the file has something else than captures.
    #[error("a capture does not start where it should")]
    Misplaced,
    /// Means that the file is something else than a recording.
    #[error("the file is no recording")]
    Foreign,
    /// Means that another version of this program wrote the recording.
    #[error("the recording has another version of the format")]
    Version,
    /// Means that nothing was recorded.
    #[error("there is no capture")]
    Empty,
}
