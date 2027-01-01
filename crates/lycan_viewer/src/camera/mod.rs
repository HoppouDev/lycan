//! Moves the camera, and lets a view that rests become smooth.

mod create;
mod flight;
mod follow;
mod hit;
mod mouse;
mod pilot;
mod pose;
mod rest;
mod room;

pub(crate) use self::create::{camera, create, smooth};
pub(crate) use self::flight::{Drive, Flight, drive};
pub(crate) use self::follow::{EYES, FOLLOW_DISTANCE, Followed, follow};
pub(crate) use self::hit::{Middle, measure};
pub(crate) use self::mouse::{Click, SLIP, Touch, steer};
pub(crate) use self::pilot::{Move, Pilot, glide, plan};
pub(crate) use self::pose::SIDE;
pub(crate) use self::rest::{BEAT, Motion, Stir, rest};
pub(crate) use self::room::{Room, make_room};
