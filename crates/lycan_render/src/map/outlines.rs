//! Draws what others bump into as lines, for objects of which someone wants to see it.

use bevy::camera::visibility::RenderLayers;
use bevy::gizmos::config::GizmoLineConfig;
use bevy::prelude::*;
use lycan_map::{Form, Wire};

use super::MAP_LAYER;
use super::land::Land;
use super::objects::{Objects, Part};
use crate::colors::{Rgb, color};

/// Is the color of what others bump into.
const WALL: Rgb = [90, 240, 255];
/// Is the color of what only notices others.
const TRIGGER: Rgb = [255, 220, 70];
/// Is how much closer lines are than what they are on, which would cover half of them.
const CLOSER: f32 = -0.002;

/// Are the lines of the object with this number.
#[derive(Component)]
pub(super) struct Outline(usize);

/// Creates, moves and removes lines after something about the objects changed.
pub(super) fn draw(
    mut commands: Commands,
    objects: Res<Objects>,
    land: Res<Land>,
    parts: Query<(&Part, &Mesh3d)>,
    meshes: Res<Assets<Mesh>>,
    mut lines: ResMut<Assets<GizmoAsset>>,
    mut outlines: Query<(Entity, &Outline, &mut Transform)>,
) {
    let Some(root) = land.root.filter(|_| objects.is_changed()) else {
        return;
    };
    let mut missing: Vec<_> = objects.outlined().collect();
    for (entity, outline, mut place) in &mut outlines {
        let at = missing.iter().position(|object| *object == outline.0);
        match at.and_then(|at| objects.place(missing.swap_remove(at))) {
            Some(new) => drop(place.set_if_neq(new)),
            None => commands.entity(entity).despawn(),
        }
    }
    for object in missing {
        let (Some(known), Some(place)) = (objects.get(object), objects.place(object)) else {
            continue;
        };
        let mut asset = GizmoAsset::new();
        for obstacle in &known.known.obstacles {
            let shown;
            let wire = match &obstacle.form {
                Form::Own(wire) => &**wire,
                Form::Shown => {
                    let own = parts.iter().filter(|(part, _)| part.object == Some(object));
                    shown = shown_of(&known.original(), own, &meshes);
                    &shown
                }
            };
            let color = color(if obstacle.is_trigger { TRIGGER } else { WALL });
            for edge in &wire.edges {
                let [from, to] = edge.map(|corner| wire.corners[corner as usize]);
                asset.line(from, to, color);
            }
        }
        commands.spawn((
            Outline(object),
            Gizmo {
                handle: lines.add(asset),
                line_config: GizmoLineConfig {
                    width: 1.5,
                    ..default()
                },
                depth_bias: CLOSER,
            },
            place,
            RenderLayers::layer(MAP_LAYER),
            ChildOf(root),
        ));
    }
}

/// Returns the edges of what is shown of an object, seen from where the map has it.
fn shown_of<'a>(
    original: &Transform,
    parts: impl Iterator<Item = (&'a Part, &'a Mesh3d)>,
    meshes: &Assets<Mesh>,
) -> Wire {
    let to_object = original.compute_affine().inverse();
    let mut wire = Wire::default();
    // The others are what it looks like from farther away.
    let near = parts.filter(|(part, _)| part.range.start_margin.start <= 0.0);
    for (part, mesh) in near {
        let mesh = meshes.get(mesh);
        let places = mesh.and_then(|mesh| mesh.attribute(Mesh::ATTRIBUTE_POSITION));
        let places = places.and_then(|places| places.as_float3());
        let Some((places, indices)) = places.zip(mesh.and_then(Mesh::indices)) else {
            continue;
        };
        let turn = to_object * part.place.compute_affine();
        let corners = places.iter();
        let corners = corners.map(|corner| turn.transform_point3((*corner).into()));
        let indices: Vec<u32> = indices.iter().map(|index| index as u32).collect();
        wire.add_triangles(corners, indices.as_chunks().0.iter().copied());
    }
    wire
}
