//! Knows who is there, who is chosen and what everyone does.

mod chosen;
pub(crate) mod crowd;
pub(crate) mod now;

pub(crate) use self::chosen::{BLUE, CORAL, Chosen, Selection, WHITE};
pub(crate) use self::crowd::Crowd;
pub(crate) use self::now::{Activity, Now};
