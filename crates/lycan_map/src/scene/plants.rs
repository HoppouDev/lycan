//! Reads the plants that were painted on the ground, which are no objects of the scene.

use bytemuck::{Pod, Zeroable};
use glam::{Affine3A, Vec3};

use super::Object;
use crate::error::Error;
use crate::json::turn;
use crate::resource::Reader;

/// Is where a plant stands.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct Plant {
    place: [f32; 3],
    turn: [f32; 4],
    scale: f32,
}

/// Reads all plants, which are sorted by their models.
pub(super) fn read(blob: &[u8]) -> Result<Vec<Object>, Error> {
    let mut reader = Reader::new(blob);
    let _version: u32 = reader.read()?;
    let mut plants = Vec::new();
    for _ in 0..reader.read::<u32>()? {
        let model = reader.text()?;
        for _ in 0..reader.read::<u32>()? {
            let plant: Plant = reader.read()?;
            // The last byte is only for the editor.
            reader.take(1)?;
            plants.push(Object {
                model: model.to_owned(),
                material: None,
                place: Affine3A::from_scale_rotation_translation(
                    Vec3::splat(plant.scale),
                    turn(plant.turn),
                    Vec3::from_array(plant.place),
                ),
            });
        }
    }
    Ok(plants)
}
