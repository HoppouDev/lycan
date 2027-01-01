//! Reads maps and characters of the game from the workshop files that Steam keeps on this computer.
//!
//! [`fetch`] makes a copy of them for Mouse Fishing, which no update changes.
//!
//! [`Map::open`] returns meshes, textures and where they stand, without knowing how to draw them.
//! [`Wardrobe::open`] returns everything of which characters are made, and dresses them.
//! All places are in inches with z up, like in recordings.

#![forbid(unsafe_code)]

mod addon;
mod animation;
mod character;
mod cut;
mod error;
mod folders;
mod ground;
mod json;
mod kv3;
mod landscape;
mod light;
mod map;
mod material;
mod mesh;
mod model;
mod names;
mod object;
mod obstacle;
mod pieces;
mod probe;
mod resource;
mod scene;
mod shape;
mod texture;
mod weather;

pub use crate::addon::{FetchError, console_command, fetch};
pub use crate::animation::{Actor, Animations, Event, Placed, Pose, Value};
pub use crate::character::{
    Catch, Grip, Hold, Lean, Outfit, Pace, Physique, Piece, STEPS, Skinned, Species, Sprite, Swim,
    Swing, Thing, Trigger, Walk, Wardrobe, Weight, Worn,
};
pub use crate::cut::Area;
pub use crate::error::Error;
pub use crate::folders::{game, version};
pub use crate::ground::{Ground, Layer, Print, Soil};
pub use crate::landscape::Fragment;
pub use crate::light::Light;
pub use crate::map::Map;
pub use crate::material::{
    Bank, BankLayer, Bend, Breeze, Bumps, Face, Fish, Flow, Fur, Fuzz, Glass, Kind, Material,
    Pictures, Plant, Shimmer, Shine, Skin, Tile, Varied, Water, Wind, Wings,
};
pub use crate::mesh::{Corners, Mesh};
pub use crate::model::bones::{Bind, Bone};
pub use crate::model::physics::{Body, Collider, Drive, Joint, Limb, Ragdoll, Solid, Surface};
pub use crate::object::{Ids, Object};
pub use crate::obstacle::{Form, Obstacle, Wire};
pub use crate::probe::Probe;
pub use crate::scene::{Keeper, Reach};
pub use crate::shape::{Far, Placement, Shape};
pub use crate::texture::{Content, Format, Layout, Pixels, Texture};
pub use crate::weather::{Air, Change, Clouds, DEW_GROUPS, Dewdrop, Distance, Mist, Rain, Weather};
