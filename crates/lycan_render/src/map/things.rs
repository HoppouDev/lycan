//! Shows what characters hold, such as fishing rods.

use std::collections::HashMap;
use std::sync::Arc;

use bevy::camera::primitives::Aabb;
use bevy::camera::visibility::RenderLayers;
use bevy::light::NotShadowCaster;
use bevy::mesh::MeshTag;
use bevy::prelude::*;
use lycan_map::Wardrobe;

use super::MAP_LAYER;
use super::characters::{Cast, Moving, cover};
use super::land::{Coat, Stock};

/// Is how many times more space a fish needs while it flops.
const ROOM: f32 = 1.5;

/// Is something that characters can hold, with its name in recordings.
///
/// It is in inches with z up, so whoever spawns it has to turn and scale it.
/// Nothing shows for an unknown name.
#[derive(Clone, Component, Debug, Eq, PartialEq)]
#[require(Transform, Visibility, Moving)]
pub struct Thing(pub Arc<str>);

/// Lets a fish flop.
#[derive(Clone, Component, Copy, Debug, Default, Eq, PartialEq)]
pub struct Flops {
    /// Says how it is held.
    pub way: Way,
    /// Is another number for each fish, so that they don't all move together.
    pub start: u16,
    /// Is how much it shines from 0 to 255, if it is a shiny one.
    pub shine: u8,
}

/// Says how somebody holds a fish.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Way {
    /// Was caught.
    #[default]
    Caught,
    /// Is shown off with one hand.
    Small,
    /// Is shown off with both hands.
    Large,
}

impl Flops {
    /// Returns the number for the shader.
    fn tag(self) -> MeshTag {
        MeshTag::new(u32::from(self.shine) | (self.way as u32) << 8 | u32::from(self.start) << 16)
    }
}

/// Has the parts of everything that characters can hold, by its name.
pub(super) type Things = HashMap<Arc<str>, Vec<Part>>;

/// Is a part of a thing, which has a material of its own.
#[derive(Debug)]
pub(super) struct Part {
    mesh: Handle<Mesh>,
    space: Aabb,
    coat: Coat,
    casts_shadow: bool,
}

/// Prepares everything in a wardrobe that has these meshes.
pub(super) fn prepare(
    wardrobe: &Wardrobe,
    meshes: Vec<Vec<(Mesh, Aabb)>>,
    stock: &mut Stock,
    images: &[Handle<Image>],
) -> Things {
    let things = wardrobe.things.iter().zip(meshes);
    let things = things.map(|(thing, meshes)| {
        let parts = wardrobe.coats(thing).zip(meshes);
        let parts = parts.map(|(material, (mesh, mut space))| {
            if thing.catch.is_some() {
                // It bends out of its own space.
                space.half_extents *= ROOM;
            }
            (material, mesh, space)
        });
        let parts = parts.map(|(material, mesh, space)| Part {
            mesh: stock.meshes.add(mesh),
            space,
            coat: stock.coat(material, images),
            casts_shadow: material.casts_shadow,
        });
        (thing.name.as_str().into(), parts.collect())
    });
    things.collect()
}

/// Gives new things their parts, and all of them after a new wardrobe.
pub(super) fn show(
    mut commands: Commands,
    cast: Res<Cast>,
    mut seen: Local<u32>,
    things: Query<(Entity, Ref<Thing>, Option<Ref<Flops>>, Option<&Children>)>,
    mut tags: Query<&mut MeshTag>,
) {
    let is_new = std::mem::replace(&mut *seen, cast.version()) != cast.version();
    for (entity, thing, flops, parts) in &things {
        let tag = flops.as_deref().copied().unwrap_or_default().tag();
        if !is_new && !thing.is_changed() {
            if flops.is_some_and(|flops| flops.is_changed()) {
                let mut tags = tags.iter_many_mut(parts.into_iter().flatten());
                while let Some(Ok(mut old)) = tags.fetch_next() {
                    old.set_if_neq(tag.clone());
                }
            }
            continue;
        }
        let mut entity = commands.entity(entity);
        entity.despawn_related::<Children>();
        let parts = cast.things().and_then(|things| things.get(&thing.0));
        entity.with_children(|children| {
            for part in parts.into_iter().flatten() {
                let mut child = children.spawn((
                    Mesh3d(part.mesh.clone()),
                    part.space,
                    RenderLayers::layer(MAP_LAYER),
                    tag.clone(),
                ));
                cover(&mut child, part.coat.clone());
                if !part.casts_shadow {
                    child.insert(NotShadowCaster);
                }
            }
        });
    }
}
