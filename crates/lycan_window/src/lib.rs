//! Has the window of the viewer with all of its parts, which are written in Slint.
//!
//! Slint turns the files in `ui` into Rust that needs `unsafe`, which is why it has its own crate.

#[expect(
    clippy::clone_on_ref_ptr,
    clippy::unwrap_used,
    missing_debug_implementations,
    missing_docs,
    unreachable_pub,
    reason = "Slint writes this code"
)]
mod generated {
    slint::include_modules!();
}

pub use generated::{
    Action, Do, Event, Field, Friend, KeyEntry, KeyGroup, MainWindow, Mark, Note, Object, Offer,
    Person, Room, Row, Show, Span, Spot, Symbol, Theme, Tick,
};
