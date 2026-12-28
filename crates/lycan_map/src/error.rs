//! Says why a file of the game can't be used.

use std::io;

use thiserror::Error;

/// Says why a file of the game can't be used.
#[derive(Debug, Error)]
pub enum Error {
    /// Says that the file can't be read from the disk.
    #[error("the file can't be read")]
    Read(#[from] io::Error),
    /// Says that the file ends before something that it points to.
    #[error("the file ends too early")]
    Short,
    /// Says that a part is missing.
    #[error("there is no {0}")]
    Missing(&'static str),
    /// Says that a part has a form that this crate doesn't know.
    #[error("the {0} has an unknown form")]
    Unknown(&'static str),
    /// Says that data in the file is broken.
    #[error("the data is invalid: {0}")]
    Data(#[from] heatel::Error),
    /// Says that text in the file is no valid JSON.
    #[error("the text is invalid")]
    Text(#[from] serde_json::Error),
}
