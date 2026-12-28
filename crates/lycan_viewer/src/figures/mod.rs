//! Shows people as figures.

pub(crate) mod trails;
pub(crate) mod watch;

use std::f32::consts::FRAC_PI_2;

use bevy::camera::visibility::{NoFrustumCulling, RenderLayers};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use lycan_recording::{METERS, PlayerId};
use lycan_render::colors::color;

use crate::camera::{Followed, Stir};
use crate::people::{BLUE, CORAL, Chosen, Crowd, WHITE};
use crate::playback::Someone;
use crate::settings::Settings;
use crate::view::VIEW_LAYER;

/// Is how high a player is who stands, in meters.
pub(crate) const HEIGHT: f32 = 72.0 * METERS;
/// Is thinner than a player in the game, so that a crowd stays apart.
pub(crate) const RADIUS: f32 = 0.3;

/// Is the figure of a player.
#[derive(Component, Debug)]
pub(crate) struct Figure(pub(crate) PlayerId);

/// Has the shape and the colors of figures.
#[derive(Debug, Resource)]
pub(crate) struct Shapes {
    mesh: Handle<Mesh>,
    you: Handle<StandardMaterial>,
    chosen: Handle<StandardMaterial>,
    others: Handle<StandardMaterial>,
}

impl Shapes {
    fn material(&self, player: PlayerId, chosen: &Chosen) -> &Handle<StandardMaterial> {
        match player {
            _ if chosen.contains(player) => &self.chosen,
            PlayerId::YOU => &self.you,
            _ => &self.others,
        }
    }
}

/// Creates the shape of figures.
pub(crate) fn prepare(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mut body = Capsule3d::new(RADIUS, HEIGHT - 2.0 * RADIUS).mesh().build();
    // A visor shows where someone looks. The figure stands on the ground and faces -z.
    let visor = Cuboid::new(1.3 * RADIUS, 0.12, 0.3).mesh().build();
    let place = Transform::from_xyz(0.0, HEIGHT / 2.0 - RADIUS, -RADIUS);
    let _ = body.merge(&visor.transformed_by(place));
    body.translate_by(Vec3::Y * HEIGHT / 2.0);
    let mut material = |rgb| {
        let color = color(rgb);
        materials.add(StandardMaterial {
            base_color: color,
            // Figures should be easy to find, even in shadow.
            emissive: color.to_linear() * 0.12,
            perceptual_roughness: 0.9,
            ..default()
        })
    };
    commands.insert_resource(Shapes {
        you: material(BLUE),
        chosen: material(CORAL),
        others: material(WHITE),
        mesh: meshes.add(body),
    });
}

/// Moves the figures to where everyone is.
pub(crate) fn move_figures(
    mut commands: Commands,
    crowd: Res<Crowd>,
    chosen: Res<Chosen>,
    shapes: Res<Shapes>,
    mut figures: Query<(
        Entity,
        &Figure,
        &mut Transform,
        &mut MeshMaterial3d<StandardMaterial>,
    )>,
    mut stir: ResMut<Stir>,
) {
    if !crowd.is_changed() && !chosen.is_changed() {
        return;
    }
    stir.0 |= chosen.is_changed();
    let mut missing: HashMap<PlayerId, &Someone> = crowd
        .people()
        .iter()
        .map(|someone| (someone.player, someone))
        .collect();
    for (entity, figure, mut transform, mut material) in &mut figures {
        match missing.remove(&figure.0) {
            Some(someone) => {
                *transform = stand(someone);
                let color = shapes.material(figure.0, &chosen);
                if material.0 != *color {
                    material.0 = color.clone();
                }
            }
            None => commands.entity(entity).despawn(),
        }
    }
    for someone in missing.into_values() {
        commands.spawn((
            Figure(someone.player),
            Mesh3d(shapes.mesh.clone()),
            MeshMaterial3d(shapes.material(someone.player, &chosen).clone()),
            stand(someone),
            RenderLayers::layer(VIEW_LAYER),
            // Bevy doesn't know that the middle of the view is not in the middle of the picture.
            NoFrustumCulling,
        ));
    }
}

/// Returns where the figure of someone stands.
fn stand(someone: &Someone) -> Transform {
    // A figure faces -z, while a yaw of 0 is along +x.
    let turn = Quat::from_rotation_y(someone.yaw - FRAC_PI_2);
    Transform::from_translation(someone.place).with_rotation(turn)
}

/// Hides the figure whose eyes the camera looks out of, or all of them.
pub(crate) fn hide(
    followed: Followed,
    settings: Res<Settings>,
    mut figures: Query<(&Figure, &mut Visibility)>,
    mut stir: ResMut<Stir>,
) {
    let eyes = followed.eyes();
    for (figure, mut visibility) in &mut figures {
        stir.0 |= visibility.set_if_neq(match settings.has_people && Some(figure.0) != eyes {
            true => Visibility::Inherited,
            false => Visibility::Hidden,
        });
    }
}
