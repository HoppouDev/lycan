//! Draws thin lines that hang between two places, such as those of fishing rods.
//!
//! All of them share one mesh that never changes, because new ones for each frame take long to make and to send.

use bevy::asset::RenderAssetUsages;
use bevy::camera::primitives::Aabb;
use bevy::camera::visibility::RenderLayers;
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, MeshTag, PrimitiveTopology};
use bevy::prelude::*;
use lycan_map::Material;

use super::MAP_LAYER;
use super::land::Stock;
use super::materials::surface::Surface;
use super::ready::packed;

/// Is how far the surface is from the middle of a line, in inches.
const RADIUS: f32 = 0.145_833_3;
/// Is how many sides a line has, like in the game.
const SIDES: u16 = 6;
/// Is how many parts a line has, which is enough to look round.
const PARTS: u16 = 24;
/// Is how many inches a line can hang beside the straight way, or it would vanish at the edge of the view.
const AROUND: f32 = 100.0;

/// Is the color of all lines, which the game has brighter than white.
const WHITE: [f32; 4] = [1.7, 1.7, 1.7, 1.0];

/// Is a thin white line from the place of its entity to another one.
///
/// It is in inches with z up, so whoever spawns it has to turn and scale it, and then stretch it with [`Line::stretch`].
#[derive(Clone, Component, Copy, Debug, Default, PartialEq)]
#[require(Transform, Visibility)]
pub struct Line {
    /// Is where it ends, seen from where it begins.
    pub to: Vec3,
    /// Is how much it hangs down, as a factor for the curve of the game.
    pub sag: f32,
}

impl Line {
    /// Returns what turns the mesh that all lines share into the straight way of this one.
    #[must_use]
    pub fn stretch(&self) -> Transform {
        let long = self.to.length();
        let turn = Quat::from_rotation_arc(Vec3::X, self.to.try_normalize().unwrap_or(Vec3::X));
        Transform::from_rotation(turn).with_scale(vec3(long, 1.0, 1.0))
    }

    fn tag(&self) -> MeshTag {
        MeshTag::new(self.sag.to_bits())
    }
}

/// Is what all lines share.
#[derive(Debug)]
pub(super) struct Shared {
    mesh: Handle<Mesh>,
    white: MeshMaterial3d<Surface>,
}

/// Shows new lines, and lets those that changed hang down as they should.
pub(super) fn draw(
    mut commands: Commands,
    mut stock: Stock,
    mut shared: Local<Option<Shared>>,
    mut lines: Query<(Entity, &Line, Option<&mut MeshTag>), Changed<Line>>,
) {
    for (entity, line, tag) in &mut lines {
        if let Some(mut tag) = tag {
            tag.set_if_neq(line.tag());
            continue;
        }
        let shared = shared.get_or_insert_with(|| {
            let white = Material {
                color: WHITE,
                ..Material::default()
            };
            Shared {
                mesh: stock.meshes.add(packed(tube())),
                white: stock.hanging(&white),
            }
        });
        // Its shadow would be thinner than anything that a shadow can show.
        commands.entity(entity).insert((
            Mesh3d(shared.mesh.clone()),
            shared.white.clone(),
            line.tag(),
            space(),
            RenderLayers::layer(MAP_LAYER),
            NotShadowCaster,
        ));
    }
}

/// Returns the space in which any line stays, which its mesh does not know.
fn space() -> Aabb {
    Aabb {
        center: vec3(0.5, 0.0, 0.0).into(),
        half_extents: vec3(0.5, AROUND, AROUND).into(),
    }
}

/// Returns how high the curve of the game is over the straight way, after this share of it.
///
/// It goes from 1 to 1 with these slopes at its ends.
fn slack(share: f32) -> f32 {
    const SLOPES: [f32; 2] = [-2.0145, 2.163];
    let left = 1.0 - share;
    10.0 * share * left * (SLOPES[0] * left - SLOPES[1] * share)
}

/// Returns a straight tube that goes to 1 on the x axis, with the curve as the second number for the texture.
fn tube() -> Mesh {
    let mut places = Vec::new();
    let mut normals = Vec::new();
    let mut uvs = Vec::new();
    let mut indices = Vec::new();
    for part in 0..=PARTS {
        let share = f32::from(part) / f32::from(PARTS);
        let first = places.len() as u16;
        for corner in 0..SIDES {
            let turn = std::f32::consts::TAU * f32::from(corner) / f32::from(SIDES);
            let normal = vec3(0.0, turn.cos(), turn.sin());
            places.push(vec3(share, 0.0, 0.0) + normal * RADIUS);
            normals.push(normal);
            uvs.push(vec2(0.0, slack(share)));
            if part < PARTS {
                let next = (corner + 1) % SIDES;
                let [a, b] = [first + corner, first + next];
                indices.extend([a, b, b + SIDES, a, b + SIDES, a + SIDES]);
            }
        }
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, places)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
    .with_inserted_indices(Indices::U16(indices))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_ends_where_it_should_and_hangs_in_between() {
        for to in [
            vec3(300.0, 0.0, -100.0),
            vec3(-5.0, 0.0, 0.0),
            Vec3::NEG_Z * 70.0,
        ] {
            let line = Line { to, sag: 1.0 };
            let end = line.stretch().transform_point(Vec3::X);
            assert!(end.abs_diff_eq(to, 1e-3), "{end} is not {to}");
        }
        assert!(Line::default().stretch().is_finite());
        assert_eq!([slack(0.0), slack(1.0)], [0.0; 2]);
        // The curve of the game is 5.22 inches below the straight way in the middle.
        assert!((slack(0.5) + 5.22).abs() < 0.01);
    }

    #[test]
    fn a_tube_has_its_front_outside() {
        let mesh = tube();
        let places = mesh.attribute(Mesh::ATTRIBUTE_POSITION).unwrap();
        let places: Vec<_> = (places.as_float3().unwrap().iter())
            .map(|place| Vec3::from_array(*place))
            .collect();
        let normals = mesh.attribute(Mesh::ATTRIBUTE_NORMAL).unwrap();
        let normals = normals.as_float3().unwrap();
        let indices: Vec<_> = mesh.indices().unwrap().iter().collect();
        for triangle in indices.as_chunks::<3>().0 {
            let [a, b, c] = triangle.map(|corner| places[corner]);
            let front = (b - a).cross(c - a);
            assert!(front.dot(Vec3::from_array(normals[triangle[0]])) > 0.0);
        }
    }
}
