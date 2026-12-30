//! Draws thin lines, such as those of fishing rods.

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::RenderLayers;
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use lycan_map::Material;

use super::MAP_LAYER;
use super::characters::cover;
use super::land::{Coat, Stock};

/// Is how far the surface is from the middle of a line, in inches.
const RADIUS: f32 = 0.145_833_3;
/// Is how many sides a line has, like in the game.
const SIDES: u16 = 6;

/// Is the color of all lines, which the game has brighter than white.
const WHITE: [f32; 4] = [1.7, 1.7, 1.7, 1.0];

/// Is a thin white line through some points.
///
/// It is in inches with z up, so whoever spawns it has to turn and scale it.
#[derive(Clone, Component, Debug, Default, PartialEq)]
#[require(Transform, Visibility)]
pub struct Line(pub Vec<Vec3>);

/// Gives all lines that changed their new shape.
pub(super) fn draw(
    mut commands: Commands,
    mut stock: Stock,
    mut white: Local<Option<Coat>>,
    lines: Query<(Entity, &Line, Option<&Mesh3d>), Changed<Line>>,
) {
    for (entity, line, old) in &lines {
        let mesh = tube(&line.0);
        if let Some(mut old) = old.and_then(|old| stock.meshes.get_mut(&old.0)) {
            *old = mesh;
            continue;
        }
        let white = white.get_or_insert_with(|| {
            let white = Material {
                color: WHITE,
                ..Material::default()
            };
            stock.coat(&white, &[])
        });
        let mut entity = commands.entity(entity);
        // Its shadow would be thinner than anything that a shadow can show.
        entity.insert((
            Mesh3d(stock.meshes.add(mesh)),
            RenderLayers::layer(MAP_LAYER),
            NotShadowCaster,
        ));
        cover(&mut entity, white.clone());
    }
}

/// Returns a tube around these points.
fn tube(points: &[Vec3]) -> Mesh {
    let mut places = Vec::new();
    let mut normals = Vec::new();
    let mut indices = Vec::new();
    let mut side = Vec3::X;
    for (i, point) in points.iter().enumerate() {
        let [before, after] = [i.saturating_sub(1), (i + 1).min(points.len() - 1)];
        let along = (points[after] - points[before]).normalize_or(Vec3::Z);
        // It follows the last one, so the tube is not twisted.
        side = side.reject_from_normalized(along);
        side = side
            .try_normalize()
            .unwrap_or_else(|| along.any_orthonormal_vector());
        let up = along.cross(side);
        let first = places.len() as u16;
        for corner in 0..SIDES {
            let (sin, cos) =
                (std::f32::consts::TAU * f32::from(corner) / f32::from(SIDES)).sin_cos();
            let normal = side * cos + up * sin;
            places.push(point + normal * RADIUS);
            normals.push(normal);
            if after > i {
                let next = (corner + 1) % SIDES;
                let [a, b] = [first + corner, first + next];
                indices.extend([a, b, b + SIDES, a, b + SIDES, a + SIDES]);
            }
        }
    }
    let uvs = vec![Vec2::ZERO; places.len()];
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
    fn a_tube_has_its_front_outside() {
        let mesh = tube(&[Vec3::ZERO, Vec3::X, vec3(2.0, 0.0, 1.0)]);
        let places = mesh.attribute(Mesh::ATTRIBUTE_POSITION).unwrap();
        let places = places
            .as_float3()
            .unwrap()
            .iter()
            .copied()
            .map(Vec3::from_array);
        let places: Vec<_> = places.collect();
        let normals = mesh.attribute(Mesh::ATTRIBUTE_NORMAL).unwrap();
        let normals = normals.as_float3().unwrap();
        let indices: Vec<_> = mesh.indices().unwrap().iter().collect();
        assert_eq!((places.len(), indices.len()), (18, 72));
        for triangle in indices.as_chunks::<3>().0 {
            let [a, b, c] = triangle.map(|corner| places[corner]);
            let front = (b - a).cross(c - a);
            assert!(front.dot(Vec3::from_array(normals[triangle[0]])) > 0.0);
        }
        assert!(tube(&[]).indices().unwrap().is_empty());
    }
}
