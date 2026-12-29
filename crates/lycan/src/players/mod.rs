//! Finds the players in the running game and reads where they are and which way they face.
//!
//! It knows the sandbox gamemode and Mouse Fishing.

mod body;
mod components;
mod layout;
mod mouse;
mod sandbox;

use glam::Vec3;
use mat::{Addr, Process, Ptr64, Result};

pub(crate) use self::body::world;
pub(crate) use self::components::Index;
pub(crate) use self::layout::check_layout;
use crate::objects::{Object, Objects};
use crate::types::network_object::NetworkObject;

/// Holds where a player is and which way they face at one moment.
#[derive(Debug)]
pub struct Sample {
    /// Is what the player calls themself.
    pub name: String,
    /// Is the map that is loaded.
    pub scene: String,
    /// Tells whether this is the player at this computer.
    pub is_local: bool,
    /// Is at the player's feet, in the world.
    pub position: Vec3,
    /// Is in degrees from -180 to 180, with 0 along +x and 90 along +y.
    ///
    /// In Mouse Fishing, it is where the body faces, because others don't share where they look.
    pub yaw: f32,
    /// Is how far the body is turned down and then rolled to the right, in degrees.
    pub(crate) tilt: [f32; 2],
    /// Leads to the connection of the player, and is null when nobody else can join.
    pub(crate) network: Ptr64<NetworkObject>,
    /// Leads to everything else about the player, which only Mouse Fishing has.
    pub(crate) mouse: Option<Object>,
}

/// Reads the players as they are now, and none while nobody is alive, with the index of their scene.
///
/// # Errors
///
/// Fails while no known game is played, or for good once s&box is gone.
pub(crate) fn read(sbox: &Process, objects: &Objects) -> Result<(Vec<Sample>, Index)> {
    match sandbox::everyone(sbox, &objects.map) {
        Err(e) if e.is_fatal() => Err(e),
        Ok(found) if !found.0.is_empty() => Ok(found),
        _ => mouse::everyone(sbox, objects),
    }
}

/// Reads the player at each address, without those that left or moved in memory meanwhile.
fn read_each(
    addresses: Vec<Addr>,
    read: impl Fn(Addr) -> Result<Option<Sample>>,
) -> Result<Vec<Sample>> {
    let mut samples = Vec::with_capacity(addresses.len());
    for at in addresses {
        match read(at) {
            Ok(sample) => samples.extend(sample),
            Err(e) if e.is_fatal() => return Err(e),
            Err(_) => {}
        }
    }
    Ok(samples)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Returns a player on a map.
    pub(crate) fn sample(name: &str, scene: &str) -> Sample {
        Sample {
            name: name.to_owned(),
            scene: scene.to_owned(),
            is_local: false,
            position: Vec3::new(1.0, 2.0, 3.0),
            yaw: -90.0,
            tilt: [0.0; 2],
            network: Ptr64::new(0),
            mouse: None,
        }
    }
}
