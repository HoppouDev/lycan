//! Shows people as characters, or as capsules while there are none.

pub(crate) mod act;
pub(crate) mod animals;
pub(crate) mod dandelions;
pub(crate) mod dew;
pub(crate) mod effects;
pub(crate) mod fireworks;
mod fish;
pub(crate) mod gear;
pub(crate) mod keepers;
mod line;
pub(crate) mod reel;
pub(crate) mod swing;
pub(crate) mod things;
pub(crate) mod trails;
pub(crate) mod wake;
pub(crate) mod watch;

use std::f32::consts::FRAC_PI_2;

use bevy::camera::visibility::{NoFrustumCulling, RenderLayers};
use bevy::ecs::system::SystemParam;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use lycan_map::Species;
use lycan_recording::{METERS, PlayerId};
use lycan_render::colors::color;
use lycan_render::{Cast, Character, Land, Rig};

use self::act::Act;
use self::keepers::Attendant;
use self::reel::Reel;
use self::swing::Bones;
use self::things::Swings;
use self::wake::Wake;
use crate::camera::{Followed, Stir};
use crate::people::{BLUE, CORAL, Chosen, Crowd, WHITE};
use crate::playback::Someone;
use crate::settings::Settings;
use crate::view::VIEW_LAYER;

/// Is how high a player is who stands, in meters.
pub(crate) const HEIGHT: f32 = 72.0 * METERS;
/// Is how high the middle of a head is, in meters.
const HEAD: f32 = HEIGHT * 0.8;
/// Is thinner than a player in the game, so that a crowd stays apart.
pub(crate) const RADIUS: f32 = 0.3;

/// Is the figure of a player.
#[derive(Component, Debug)]
#[require(Act, Wake)]
pub(crate) struct Figure(pub(crate) PlayerId);

/// Finds the heads of people, whose bones are where they belong at the shown moment.
#[derive(SystemParam)]
pub(crate) struct Heads<'w, 's> {
    cast: Res<'w, Cast>,
    figures: Query<'w, 's, (&'static Figure, &'static Rig)>,
    bones: Bones<'w, 's>,
}

impl Heads<'_, '_> {
    /// Returns where the bone of someone's head is in the world, if they have a body.
    pub(crate) fn find(&self, player: PlayerId) -> Option<Vec3> {
        let bone = self.bone()?;
        let (_, rig) = self.figures.iter().find(|(figure, _)| figure.0 == player)?;
        self.place(rig, bone)
    }

    /// Returns the same for everyone at once, which spares looking for each of them.
    pub(crate) fn all(&self) -> HashMap<PlayerId, Vec3> {
        let Some(bone) = self.bone() else {
            return HashMap::default();
        };
        let figures = self.figures.iter();
        let heads = figures.filter_map(|(figure, rig)| Some((figure.0, self.place(rig, bone)?)));
        heads.collect()
    }

    /// Returns the number of the head among the bones of everybody.
    fn bone(&self) -> Option<usize> {
        let body = self.cast.body(Species::Mouse)?;
        body.bones.iter().position(|bone| bone.name == "head")
    }

    fn place(&self, rig: &Rig, bone: usize) -> Option<Vec3> {
        Some(self.bones.in_world(*rig.bones.get(bone)?).translation)
    }
}

/// Has the shape and the colors of capsules.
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

    /// Returns what shows a player without a character.
    fn capsule(&self, player: PlayerId, chosen: &Chosen) -> impl Bundle {
        let material = self.material(player, chosen).clone();
        (Mesh3d(self.mesh.clone()), MeshMaterial3d(material))
    }
}

/// Creates the shape of capsules.
pub(crate) fn prepare(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mut body = Capsule3d::new(RADIUS, HEIGHT - 2.0 * RADIUS).mesh().build();
    // A visor shows where someone looks.
    let visor = Cuboid::new(1.3 * RADIUS, 0.12, 0.3).mesh().build();
    let place = Transform::from_xyz(0.0, HEIGHT / 2.0 - RADIUS, -RADIUS);
    let _ = body.merge(&visor.transformed_by(place));
    body.translate_by(Vec3::Y * HEIGHT / 2.0);
    // Like a character, it stands on the ground and faces +x.
    body.rotate_by(Quat::from_rotation_y(-FRAC_PI_2));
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

/// Moves the figures to where everyone is, and dresses them.
pub(crate) fn move_figures(
    mut commands: Commands,
    crowd: Res<Crowd>,
    chosen: Res<Chosen>,
    shapes: Res<Shapes>,
    (cast, land, swings, mut had_bodies): (Res<Cast>, Res<Land>, Res<Swings>, Local<bool>),
    mut figures: Query<(Entity, &Figure, &mut Transform, &mut Character)>,
    mut stir: ResMut<Stir>,
) {
    // Only the camera of a map draws characters.
    let has_bodies = cast.is_ready() && land.is_there();
    let is_other = std::mem::replace(&mut *had_bodies, has_bodies) != has_bodies;
    if !crowd.is_changed() && !chosen.is_changed() && !is_other {
        return;
    }
    let is_colored = chosen.is_changed() || is_other;
    stir.0 |= is_colored;
    let mut missing: HashMap<PlayerId, (&Someone, &str)> = crowd
        .dressed()
        .map(|(someone, outfit)| (someone.player, (someone, outfit)))
        .collect();
    for (entity, figure, mut transform, mut character) in &mut figures {
        let Some((someone, outfit)) = missing.remove(&figure.0) else {
            commands.entity(entity).despawn();
            continue;
        };
        *transform = stand(someone, &swings);
        // A change would dress them again.
        if character.outfit != outfit {
            outfit.clone_into(&mut character.outfit);
        }
        if is_colored {
            let mut figure = commands.entity(entity);
            match has_bodies {
                true => figure.remove::<(Mesh3d, MeshMaterial3d<StandardMaterial>)>(),
                false => figure.insert(shapes.capsule(someone.player, &chosen)),
            };
        }
    }
    for (someone, outfit) in missing.into_values() {
        let outfit = outfit.to_owned();
        let mut figure = commands.spawn((
            Figure(someone.player),
            Character {
                outfit,
                ..default()
            },
            stand(someone, &swings),
            RenderLayers::layer(VIEW_LAYER),
            // Bevy doesn't know that the middle of the view is not in the middle of the picture.
            NoFrustumCulling,
        ));
        if !has_bodies {
            figure.insert(shapes.capsule(someone.player, &chosen));
        }
    }
}

/// Returns where the figure of someone stands.
fn stand(someone: &Someone, swings: &Swings) -> Transform {
    // A figure faces +x, and so does a yaw of 0.
    let [down, right] = someone.tilt.to_array().map(f32::to_radians);
    let tilt = Quat::from_rotation_z(-down) * Quat::from_rotation_x(right);
    let turn = Quat::from_rotation_y(someone.yaw) * tilt;
    let turn = swings.turn(someone.player).unwrap_or(turn);
    Transform::from_translation(someone.place).with_rotation(turn)
}

/// Hides the figure whose eyes the camera looks out of, and everyone that the settings leave out.
///
/// Without a map, its shopkeepers would stand in the air.
pub(crate) fn hide(
    followed: Followed,
    settings: Res<Settings>,
    mut figures: Query<(&Figure, &mut Visibility)>,
    mut others: Query<(&mut Visibility, Has<Attendant>), (With<Reel>, Without<Figure>)>,
    mut stir: ResMut<Stir>,
) {
    let eyes = followed.eyes();
    for (figure, mut visibility) in &mut figures {
        stir.0 |= visibility.set_if_neq(match settings.has_people && Some(figure.0) != eyes {
            true => Visibility::Inherited,
            false => Visibility::Hidden,
        });
    }
    for (mut visibility, needs_map) in &mut others {
        let is_shown = settings.has_animals && (settings.has_map || !needs_map);
        stir.0 |= visibility.set_if_neq(match is_shown {
            true => Visibility::Inherited,
            false => Visibility::Hidden,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn figures_tilt_to_where_they_face() {
        let turn = |yaw: f32, tilt| {
            let someone = Someone {
                player: PlayerId::YOU,
                place: Vec3::ZERO,
                yaw,
                tilt,
            };
            stand(&someone, &Swings::default())
        };
        // Someone who faces -z looks down, and then lies on their right side.
        let down = turn(FRAC_PI_2, vec2(90.0, 0.0));
        assert!((down * Vec3::X).distance(Vec3::NEG_Y) < 1e-6);
        assert!((down * Vec3::Y).distance(Vec3::NEG_Z) < 1e-6);
        let right = turn(FRAC_PI_2, vec2(0.0, 90.0));
        assert!((right * Vec3::X).distance(Vec3::NEG_Z) < 1e-6);
        assert!((right * Vec3::Y).distance(Vec3::X) < 1e-6);
    }
}
