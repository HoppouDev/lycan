//! Shows people as figures with a name and a trail.

use std::collections::BTreeSet;

use crate::colors::Rgb;
use crate::words::METERS;
use bevy::camera::visibility::{NoFrustumCulling, RenderLayers};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;

use crate::camera::{Followed, Stir};
use crate::playback::{Playback, Someone, everyone, trails};
use crate::recording::Opened;
use crate::viewer::color;

/// Is how high a player is who stands, in meters.
pub(crate) const HEIGHT: f32 = 72.0 * METERS;
/// Is thinner than a player in the game, so that a crowd stays apart.
pub(crate) const RADIUS: f32 = 0.3;

/// Marks the player who recorded, as the interface does.
const BLUE: Rgb = [142, 203, 255];
/// Marks whoever is chosen, as the interface does.
const CORAL: Rgb = [255, 144, 104];
/// Is for everyone else.
const WHITE: Rgb = [241, 243, 247];

/// Has everything that is in the view.
pub(crate) const VIEW_LAYER: usize = 1;

/// Is the player at the computer that recorded.
pub(crate) const YOU: u16 = 0;

/// Says whom the user chose.
#[derive(Debug, Default, Resource)]
pub(crate) struct Chosen {
    players: BTreeSet<u16>,
    /// Is the one who was chosen last.
    last: Option<u16>,
}

impl Chosen {
    /// Chooses only this person.
    pub(crate) fn pick(&mut self, player: u16) {
        self.players = BTreeSet::from([player]);
        self.last = Some(player);
    }

    /// Chooses someone in addition to others.
    pub(crate) fn add(&mut self, player: u16) {
        self.players.insert(player);
        self.last = Some(player);
    }

    /// Chooses someone in addition to others, or stops doing so.
    pub(crate) fn toggle(&mut self, player: u16) {
        if self.players.remove(&player) {
            self.last = self.last.filter(|last| *last != player);
            self.last = self.last.or(self.players.last().copied());
        } else {
            self.add(player);
        }
    }

    /// Chooses what a click on someone asks for.
    pub(crate) fn click(&mut self, player: u16, adds: bool) {
        match adds {
            true => self.toggle(player),
            false => self.pick(player),
        }
    }

    pub(crate) fn contains(&self, player: u16) -> bool {
        self.players.contains(&player)
    }

    /// Returns whom the camera can follow.
    pub(crate) fn last(&self) -> Option<u16> {
        self.last
    }

    pub(crate) fn players(&self) -> impl Iterator<Item = u16> {
        self.players.iter().copied()
    }

    /// Returns the color of someone.
    pub(crate) fn color(&self, player: u16) -> Color {
        match player {
            _ if self.contains(player) => color(CORAL),
            YOU => color(BLUE),
            _ => color(WHITE),
        }
    }
}

/// Has everyone who is there at the shown moment.
#[derive(Debug, Default, PartialEq, Resource)]
pub(crate) struct Crowd {
    people: Vec<Someone>,
    /// Has the way that each of them took.
    trails: Vec<Vec<Vec3>>,
}

impl Crowd {
    pub(crate) fn people(&self) -> &[Someone] {
        &self.people
    }

    pub(crate) fn find(&self, player: u16) -> Option<&Someone> {
        self.people.iter().find(|someone| someone.player == player)
    }
}

/// Is the figure of a player.
#[derive(Component, Debug)]
pub(crate) struct Figure(pub(crate) u16);

/// Has the shape and the colors of figures.
#[derive(Debug, Resource)]
pub(crate) struct Shapes {
    mesh: Handle<Mesh>,
    you: Handle<StandardMaterial>,
    chosen: Handle<StandardMaterial>,
    others: Handle<StandardMaterial>,
}

impl Shapes {
    fn material(&self, player: u16, chosen: &Chosen) -> &Handle<StandardMaterial> {
        match player {
            _ if chosen.contains(player) => &self.chosen,
            YOU => &self.you,
            _ => &self.others,
        }
    }
}

/// Creates the shape of figures.
pub(crate) fn prepare(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut gizmos: ResMut<GizmoConfigStore>,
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
    let (config, _) = gizmos.config_mut::<DefaultGizmoConfigGroup>();
    config.line.width = 2.5;
    config.render_layers = RenderLayers::layer(VIEW_LAYER);
}

/// Finds out who is there when the moment or the recording changed.
pub(crate) fn look(
    playback: Res<Playback>,
    opened: Option<Res<Opened>>,
    mut crowd: ResMut<Crowd>,
    mut last: Local<Option<f64>>,
) {
    let Some(opened) = opened else {
        return;
    };
    if opened.is_changed() || *last != Some(playback.moment) {
        *last = Some(playback.moment);
        let people = everyone(&opened, playback.moment);
        let trails = trails(&opened, playback.moment, &people);
        // Time goes on all the time, but the view only has to change when someone moves.
        crowd.set_if_neq(Crowd { people, trails });
    }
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
    stir.0 = true;
    let mut missing: HashMap<u16, &Someone> = crowd
        .people
        .iter()
        .map(|someone| (someone.player, someone))
        .collect();
    let stand = |someone: &Someone| {
        // A figure faces -z, while a yaw of 0 is along +x.
        let turn = Quat::from_rotation_y(someone.yaw - std::f32::consts::FRAC_PI_2);
        Transform::from_translation(someone.place).with_rotation(turn)
    };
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

/// Hides the figure whose eyes the camera looks out of.
pub(crate) fn hide(followed: Followed, mut figures: Query<(&Figure, &mut Visibility)>) {
    let eyes = followed.eyes();
    for (figure, mut visibility) in &mut figures {
        visibility.set_if_neq(match Some(figure.0) == eyes {
            true => Visibility::Hidden,
            false => Visibility::Inherited,
        });
    }
}

/// Draws the way that everyone took, which fades into the past.
pub(crate) fn draw_trails(crowd: Res<Crowd>, chosen: Res<Chosen>, mut gizmos: Gizmos) {
    for (someone, trail) in crowd.people.iter().zip(&crowd.trails) {
        let color = chosen.color(someone.player);
        // Everyone else's trails must not hide the ones of the picked people.
        let is_picked = chosen.players().any(|player| player == someone.player);
        let strength = if is_picked { 1.0 } else { 0.35 };
        let last = trail.len().max(2) - 1;
        gizmos.linestrip_gradient(trail.iter().enumerate().map(|(index, place)| {
            let age = index as f32 / last as f32;
            // Feet are in the middle of the surface, which would hide the trail.
            (
                *place + Vec3::Y * 0.5,
                color.with_alpha(strength * (1.0 - age)),
            )
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_choice_is_someone_who_is_still_chosen() {
        let mut chosen = Chosen::default();
        chosen.pick(7);
        chosen.pick(3);
        chosen.add(5);
        chosen.add(9);
        assert_eq!(chosen.players().collect::<Vec<_>>(), [3, 5, 9]);
        assert_eq!(chosen.last(), Some(9));
        chosen.toggle(3);
        assert_eq!(chosen.last(), Some(9));
        chosen.toggle(9);
        assert_eq!(chosen.last(), Some(5));
        chosen.toggle(5);
        assert_eq!(chosen.last(), None);
        assert_eq!(chosen.players().count(), 0);
    }
}
