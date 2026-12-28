//! Shows people as figures with a name and a trail.

use std::collections::BTreeSet;
use std::ops::Range;
use std::time::Duration;

use bevy::camera::visibility::{NoFrustumCulling, RenderLayers};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use lycan_recording::{METERS, PlayerId};

use crate::camera::{Followed, Motion, Stir, View};
use crate::playback::{FRESH, Playback, Someone, everyone, trails};
use crate::recording::Opened;
use crate::render::colors::Rgb;
use crate::settings::Settings;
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

/// Tells what a click on someone does with those who were chosen before.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Selection {
    /// Chooses only this person.
    Replace,
    /// Chooses this person as well, or not any more.
    Toggle,
}

/// Says whom the user chose.
#[derive(Debug, Default, Resource)]
pub(crate) struct Chosen {
    players: BTreeSet<PlayerId>,
    /// Is the one who was chosen last.
    last: Option<PlayerId>,
}

impl Chosen {
    /// Chooses only this person.
    pub(crate) fn pick(&mut self, player: PlayerId) {
        self.players = BTreeSet::from([player]);
        self.last = Some(player);
    }

    /// Chooses someone in addition to others.
    pub(crate) fn add(&mut self, player: PlayerId) {
        self.players.insert(player);
        self.last = Some(player);
    }

    /// Chooses someone in addition to others, or stops doing so.
    fn toggle(&mut self, player: PlayerId) {
        if self.players.remove(&player) {
            self.last = self.last.filter(|last| *last != player);
            self.last = self.last.or(self.players.last().copied());
        } else {
            self.add(player);
        }
    }

    /// Chooses what a click on someone asks for.
    ///
    /// Once nobody is chosen any more, nothing follows or filters them.
    pub(crate) fn click(
        &mut self,
        player: PlayerId,
        selection: Selection,
        settings: &mut Settings,
    ) {
        match selection {
            Selection::Toggle => self.toggle(player),
            Selection::Replace => self.pick(player),
        }
        if self.last.is_none() {
            settings.let_go();
        }
    }

    pub(crate) fn contains(&self, player: PlayerId) -> bool {
        self.players.contains(&player)
    }

    /// Returns whom the camera can follow.
    pub(crate) fn last(&self) -> Option<PlayerId> {
        self.last
    }

    pub(crate) fn players(&self) -> impl Iterator<Item = PlayerId> {
        self.players.iter().copied()
    }

    /// Returns the color of someone.
    pub(crate) fn color(&self, player: PlayerId) -> Color {
        match player {
            _ if self.contains(player) => color(CORAL),
            PlayerId::YOU => color(BLUE),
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

    pub(crate) fn find(&self, player: PlayerId) -> Option<&Someone> {
        self.people.iter().find(|someone| someone.player == player)
    }
}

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
    mut gizmos: ResMut<GizmoConfigStore>,
    mut assets: ResMut<Assets<GizmoAsset>>,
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
    let lines = assets.add(GizmoAsset::new());
    commands.spawn((
        Gizmo {
            handle: lines.clone(),
            line_config: config.line.clone(),
            depth_bias: config.depth_bias,
        },
        RenderLayers::layer(VIEW_LAYER),
    ));
    commands.insert_resource(Past {
        lines,
        trails: Vec::new(),
    });
}

/// Finds out who is there when the moment or the recording changed.
pub(crate) fn look(
    playback: Res<Playback>,
    opened: Option<Res<Opened>>,
    mut crowd: ResMut<Crowd>,
    mut last: Local<Option<Duration>>,
) {
    let Some(opened) = opened else {
        crowd.set_if_neq(Crowd::default());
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

/// Is how far someone moves in pixels until it can be seen, as names only move by whole ones.
const SEEN: f32 = 0.5;
/// Is how far the visor of a figure is from its middle, in meters.
const VISOR: f32 = 1.5 * RADIUS;
/// Is how long people have to stand still until the view is averaged.
const CALM: Duration = Duration::from_millis(500);

/// Is what the last picture shows.
#[derive(Default)]
pub(crate) struct Drawn {
    people: Vec<Someone>,
    /// Is when it was drawn.
    at: Duration,
    /// Is when anyone moved the last time.
    moved: Duration,
}

/// Returns how many pixels someone moved on a picture with this height.
fn shift(clip: Mat4, height: f32, from: &Someone, to: &Someone) -> f32 {
    let middle = clip * (to.place + Vec3::Y * HEIGHT / 2.0).extend(1.0);
    // A meter has this many pixels there, with and without perspective.
    let scale = clip.row(1).truncate().length() * height / 2.0 / middle.w.max(RADIUS);
    let edge = 1.0 + HEIGHT * scale / height * 2.0;
    let is_in_view =
        middle.w > -HEIGHT && middle.xy().abs().max_element() <= edge * middle.w.max(RADIUS);
    match is_in_view {
        true => scale * (from.place.distance(to.place) + VISOR * (to.yaw - from.yaw).abs()),
        false => 0.0,
    }
}

/// Finds out whether people moved so far that the view has to change, and when they will have.
pub(crate) fn watch(
    crowd: Res<Crowd>,
    playback: Res<Playback>,
    time: Res<Time<Real>>,
    settings: Res<Settings>,
    camera: Single<(&Camera, &GlobalTransform), With<View>>,
    mut drawn: Local<Drawn>,
    mut stir: ResMut<Stir>,
    mut motion: ResMut<Motion>,
) {
    if !settings.has_people && !settings.has_trails {
        motion.next = None;
        return;
    }
    let now = time.elapsed();
    if crowd.is_changed() {
        drawn.moved = now;
    }
    if !playback.is_playing || now - drawn.moved > CALM {
        motion.next = None;
        stir.0 |= crowd.is_changed();
        return;
    }
    let (camera, transform) = *camera;
    let clip = camera.clip_from_view() * transform.to_matrix().inverse();
    let height = camera.physical_target_size().unwrap_or_default().y as f32;
    let is_same = drawn.people.len() == crowd.people.len();
    let mut pairs = drawn.people.iter().zip(&crowd.people);
    let shift = pairs.try_fold(0.0_f32, |most, (from, to)| {
        (is_same && from.player == to.player).then(|| most.max(shift(clip, height, from, to)))
    });
    let shift = shift.filter(|_| is_same).unwrap_or(f32::INFINITY);
    let passed = now - drawn.at;
    // Everyone goes on as fast as since the last picture.
    let whole = passed.as_secs_f32() * SEEN / shift.max(f32::MIN_POSITIVE);
    let whole = Duration::try_from_secs_f32(whole).unwrap_or(Duration::MAX);
    if shift >= SEEN {
        stir.0 = true;
        (drawn.people, drawn.at) = (crowd.people.clone(), now);
        motion.next = Some(whole);
    } else {
        motion.next = Some(whole.saturating_sub(passed));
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
    stir.0 |= chosen.is_changed();
    let mut missing: HashMap<PlayerId, &Someone> = crowd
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

/// Is the part of all trails that only changes from time to time, which stays on the graphics card.
#[derive(Debug, Resource)]
pub(crate) struct Past {
    lines: Handle<GizmoAsset>,
    /// Has what the lines show.
    trails: Vec<Vec<Vec3>>,
}

/// Returns the part of a trail that stays the same for a while.
fn past(trail: &[Vec3]) -> &[Vec3] {
    trail.get(FRESH..).unwrap_or_default()
}

/// Draws the way that everyone took, which fades into the past.
pub(crate) fn draw_trails(
    crowd: Res<Crowd>,
    chosen: Res<Chosen>,
    settings: Res<Settings>,
    mut kept: ResMut<Past>,
    mut assets: ResMut<Assets<GizmoAsset>>,
    mut stir: ResMut<Stir>,
    mut gizmos: Gizmos,
) {
    let line = |someone: &Someone, trail: &[Vec3], part: Range<usize>| {
        let color = chosen.color(someone.player);
        // Everyone else's trails must not hide the ones of the picked people.
        let is_picked = chosen.players().any(|player| player == someone.player);
        let strength = if is_picked { 1.0 } else { 0.35 };
        let last = trail.len().max(2) - 1;
        let places = trail[part.clone()].iter().zip(part);
        let places = places.map(|(place, index)| {
            let age = index as f32 / last as f32;
            // Feet are in the middle of the surface, which would hide the trail.
            (
                *place + Vec3::Y * 0.5,
                color.with_alpha(strength * (1.0 - age)),
            )
        });
        places.collect::<Vec<_>>()
    };
    let shown = match settings.has_trails {
        true => crowd.trails.as_slice(),
        false => &[],
    };
    let trails = || crowd.people.iter().zip(shown);
    for (someone, trail) in trails() {
        gizmos.linestrip_gradient(line(someone, trail, 0..trail.len().min(FRESH + 1)));
    }
    let is_same = kept.trails.len() == shown.len()
        && (kept.trails.iter().zip(shown)).all(|(old, new)| old == past(new));
    if is_same && !chosen.is_changed() {
        return;
    }
    stir.0 = true;
    kept.trails = shown.iter().map(|trail| past(trail).to_vec()).collect();
    let Some(mut lines) = assets.get_mut(&kept.lines) else {
        return;
    };
    lines.clear();
    for (someone, trail) in trails().filter(|(_, trail)| trail.len() > FRESH) {
        lines.linestrip_gradient(line(someone, trail, FRESH..trail.len()));
    }
}

#[cfg(test)]
mod tests {
    use bevy::camera::CameraProjection;

    use super::*;
    use crate::settings::Viewpoint;

    #[test]
    fn only_people_in_the_view_who_move_far_enough_count() {
        let someone = |place| Someone {
            player: PlayerId::YOU,
            place,
            yaw: 0.0,
        };
        // The camera is at the origin and looks along -z.
        let perspective = PerspectiveProjection::default().get_clip_from_view();
        let mut above = OrthographicProjection::default_3d();
        // This shows 100 m.
        above.update(100.0, 100.0);
        let above = above.get_clip_from_view();
        let step = Vec3::X * 0.1;
        let moved = |clip, place| shift(clip, 1000.0, &someone(place), &someone(place + step));
        let (near, far) = (Vec3::NEG_Z * 10.0, Vec3::NEG_Z * 1000.0);
        assert!(moved(perspective, near) > SEEN);
        assert!(moved(perspective, far) < SEEN);
        assert!((moved(above, Vec3::NEG_Z * 10.0) - 1.0).abs() < 1e-3);
        for hidden in [Vec3::Z * 10.0, vec3(100.0, 0.0, -10.0)] {
            assert_eq!(moved(perspective, hidden), 0.0);
        }
        // Someone at the camera fills the view.
        assert!(moved(perspective, Vec3::NEG_Y * HEIGHT / 2.0) > SEEN);
        let still = someone(near);
        assert_eq!(shift(perspective, 1000.0, &still, &still), 0.0);
    }

    #[test]
    fn nobody_is_there_without_a_recording() {
        let mut app = App::new();
        let someone = Someone {
            player: PlayerId::from(3),
            place: Vec3::ZERO,
            yaw: 0.0,
        };
        app.init_resource::<Playback>()
            .insert_resource(Crowd {
                people: vec![someone],
                trails: vec![Vec::new()],
            })
            .add_systems(Update, look);
        app.update();
        assert_eq!(*app.world().resource::<Crowd>(), Crowd::default());
    }

    #[test]
    fn the_last_choice_is_someone_who_is_still_chosen() {
        let mut chosen = Chosen::default();
        chosen.pick(7.into());
        chosen.pick(3.into());
        chosen.add(5.into());
        chosen.add(9.into());
        assert_eq!(
            chosen.players().collect::<Vec<_>>(),
            [3, 5, 9].map(PlayerId::from)
        );
        assert_eq!(chosen.last(), Some(9.into()));
        chosen.toggle(3.into());
        assert_eq!(chosen.last(), Some(9.into()));
        chosen.toggle(9.into());
        assert_eq!(chosen.last(), Some(5.into()));
        let mut settings = Settings {
            viewpoint: Viewpoint::Follow,
            only_chosen: true,
            ..default()
        };
        chosen.click(5.into(), Selection::Toggle, &mut settings);
        assert_eq!(chosen.last(), None);
        assert_eq!(settings.viewpoint, Viewpoint::Free);
        assert!(!settings.only_chosen);
        assert_eq!(chosen.players().count(), 0);
    }
}
