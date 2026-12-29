//! Opens recordings, and knows what happened in them.

mod captures;
mod diary;
mod events;
pub(crate) mod live;
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "the next change moves characters with it")
)]
pub(crate) mod motions;
mod offers;
mod opened;
mod outfits;
mod sums;

pub(crate) use self::diary::Behavior;
pub(crate) use self::live::{Guest, Live, Place};
pub(crate) use self::motions::Motions;
pub(crate) use self::offers::{Offer, offers, throw_away};
pub(crate) use self::opened::{MapChoice, Opened};
pub(crate) use self::outfits::Outfits;
pub(crate) use self::sums::{GRAPH, count, main_map};
