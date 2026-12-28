//! Shows a recording in 3D, and changes with the settings and the moment.

use std::path::Path;

use bevy::camera::visibility::VisibilitySystems;
use bevy::camera_controller::pan_orbit_camera::controller::MinimalPanOrbitCameraPlugin;
use bevy::camera_controller::pan_orbit_camera::prelude::PanOrbitCamera;
use bevy::light::SimulationLightSystems;
use bevy::prelude::*;
use bevy::render::renderer::{RenderDevice, RenderQueue};
use lycan::session::Session;
use lycan_recording::format::RECORDINGS;
use lycan_recording::{Moment, folder};

use crate::camera::{self, Click, Drive, Flight, Motion, Move, Pilot, Room, Stir, Touch, View};
use crate::map::{self, Land, MapPlugin};
use crate::now::{self, Now};
use crate::people::{self, Chosen, Crowd};
use crate::picture::{self, Cancel, Painter, Saved, TakePicture};
use crate::playback::{self, Playback};
use crate::recording::{self, MapChoice};
use crate::render::Textures;
use crate::render::colors::Rgb;
use crate::render::{Look, PassesPlugin, Rays, Rest};
use crate::settings::{Settings, Viewpoint};
use crate::stage::Wake;
use crate::status::Status;
use crate::workshop::{Built, News, Order, Source, Workshop};
use lycan_volume::{Choice, level};

/// Is how much light a meter of the hottest fog holds back.
const FOG: f32 = 8.0;
/// Is how often growing voxels are built in a second, which leaves some of the processor to games.
const GROWTHS: f32 = 4.0;

/// Asks to open a recording.
#[derive(Debug, Message)]
pub(crate) struct Open(pub(crate) Source);

/// Says what to do when there is nothing to open.
const NOTHING: &str =
    "There are no recordings yet. Press R to start one, or L to watch the running game.";

/// Returns a color for Bevy.
pub(crate) fn color([red, green, blue]: Rgb) -> Color {
    Color::srgb_u8(red, green, blue)
}

/// Is everything but the window and its interface.
#[derive(Debug)]
pub(crate) struct ViewerPlugin {
    /// Is missing when there is nothing to open.
    pub(crate) source: Option<Source>,
}

/// Returns what to open when the user does not say it.
///
/// That is the running game, or else the newest recording.
pub(crate) fn first() -> Option<Source> {
    if Session::find().is_ok() {
        return Some(Source::Live);
    }
    let folders = folder::all(Path::new(RECORDINGS));
    let newest = folders.into_iter().next()?;
    Some(Source::Folder(newest, MapChoice::Longest))
}

impl Plugin for ViewerPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((MinimalPanOrbitCameraPlugin, PassesPlugin, MapPlugin))
            .init_resource::<Status>()
            .init_resource::<Settings>()
            .init_resource::<Playback>()
            .init_resource::<Crowd>()
            .init_resource::<Chosen>()
            .init_resource::<Now>()
            .init_resource::<Pilot>()
            .init_resource::<Drive>()
            .init_resource::<Flight>()
            .init_resource::<Stir>()
            .init_resource::<Motion>()
            .init_resource::<Room>()
            .init_resource::<Saved>()
            .add_message::<Open>()
            .add_message::<TakePicture>()
            .add_message::<Cancel>()
            .add_message::<Move>()
            .add_message::<Touch>()
            .add_message::<Click>()
            .add_systems(Startup, people::prepare)
            .add_systems(
                PreUpdate,
                camera::steer.before(PanOrbitCamera::update_camera_positions),
            )
            .add_systems(
                Update,
                (
                    (open, receive).chain(),
                    picture::finish,
                    // Everyone in a picture stands still until all of its frames are averaged.
                    (playback::play, people::look)
                        .chain()
                        .run_if(not(any_with_component::<Painter>)),
                    people::watch,
                    people::move_figures,
                    people::hide,
                    (
                        camera::make_room,
                        camera::plan,
                        camera::drive,
                        camera::follow,
                        camera::glide,
                    )
                        .chain(),
                    now::look,
                    (picture::cancel, picture::start).chain(),
                    order.run_if(not(any_with_component::<Painter>)),
                    show_voxels,
                    people::draw_trails,
                )
                    .chain(),
            )
            .add_systems(
                PostUpdate,
                (picture::go_on, camera::rest, map::rest)
                    .chain()
                    .after(TransformSystems::Propagate)
                    // Only cameras that are on by then get shadows.
                    .before(SimulationLightSystems::UpdateDirectionalLightCascades)
                    .before(VisibilitySystems::CheckVisibility),
            );
        match &self.source {
            Some(source) => {
                app.world_mut().write_message(Open(source.clone()));
            }
            None => {
                app.insert_resource(Status::Problem(NOTHING.to_owned()));
            }
        }
    }
}

/// Shows nothing any more, because no recording is left.
pub(crate) fn close(world: &mut World) {
    world.remove_resource::<Workshop>();
    world.remove_resource::<Built>();
    world.remove_resource::<recording::Opened>();
    world.insert_resource(Status::Problem(NOTHING.to_owned()));
}

/// Starts to read a recording.
fn open(
    mut commands: Commands,
    mut asked: MessageReader<Open>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    wake: Option<Res<Wake>>,
    painters: Query<Entity, With<Painter>>,
    mut status: ResMut<Status>,
) {
    let Some(Open(source)) = asked.read().last() else {
        return;
    };
    let wake = wake.map(|wake| wake.clone());
    let wake = move || {
        if let Some(Wake(wake)) = &wake {
            wake();
        }
    };
    let text = match source {
        Source::Live => {
            // The game may take long to appear, and the last recording would look like it.
            commands.remove_resource::<Built>();
            commands.remove_resource::<recording::Opened>();
            for painter in &painters {
                commands.entity(painter).despawn();
            }
            "Looking for the game"
        }
        _ => "Opening the recording",
    };
    *status = Status::Working(text.to_owned());
    commands.insert_resource(Workshop::open(
        source.clone(),
        device.clone(),
        queue.clone(),
        wake,
    ));
}

/// Takes what the background thread finished.
fn receive(
    mut commands: Commands,
    workshop: Option<ResMut<Workshop>>,
    mut settings: ResMut<Settings>,
    mut playback: ResMut<Playback>,
    mut chosen: ResMut<Chosen>,
    mut stir: ResMut<Stir>,
    mut pilot: ResMut<Pilot>,
    mut status: ResMut<Status>,
    painters: Query<Entity, With<Painter>>,
    mut moves: MessageWriter<Move>,
    mut is_framed: Local<bool>,
) {
    let Some(mut workshop) = workshop else {
        return;
    };
    while let Some(news) = workshop.bypass_change_detection().news() {
        match news {
            News::Opened(opened) => {
                *status = Status::Idle;
                // A picture can't go on without its recording.
                painters
                    .iter()
                    .for_each(|painter| commands.entity(painter).despawn());
                *playback = Playback::start(&opened);
                workshop.bypass_change_detection().start_over();
                *chosen = Chosen::default();
                settings.time = Moment::BEGIN..Moment::MAX;
                settings.let_go();
                *is_framed = false;
                commands.remove_resource::<Built>();
                commands.insert_resource(opened);
            }
            News::Grown(opened, ticket) => {
                // The game is there again.
                if matches!(*status, Status::Working(_)) {
                    *status = Status::Idle;
                }
                commands.insert_resource(opened);
                drop(ticket);
            }
            News::Waiting(text) => *status = Status::Working(text),
            News::Failed(why) => *status = Status::Problem(why),
            News::Built(built) => {
                if !std::mem::replace(&mut *is_framed, true) {
                    *pilot = pilot.start_over();
                    moves.write(Move::Start);
                } else if playback.is_live
                    && pilot.shows_everything
                    && settings.viewpoint == Viewpoint::Free
                {
                    // The running game reaches more of the map over time.
                    moves.write(Move::Everything);
                }
                stir.0 = true;
                commands.insert_resource::<Textures>(built.textures.clone());
                commands.insert_resource(*built);
            }
        }
    }
}

/// Orders the voxels that the settings ask for.
fn order(
    workshop: Option<ResMut<Workshop>>,
    opened: Option<Res<recording::Opened>>,
    settings: Res<Settings>,
    playback: Res<Playback>,
    chosen: Res<Chosen>,
) {
    let (Some(mut workshop), Some(opened)) = (workshop, opened) else {
        return;
    };
    let mut time = settings.range(playback.moment);
    if settings.grows && playback.is_playing {
        // Playing fast makes larger steps, so that building keeps up.
        let step = (settings.speed / GROWTHS * 1000.0) as u32;
        let end = time.end.as_millis();
        time.end = Moment::from_millis(end - end % step.max(1));
    }
    let is_filtered = settings.only_chosen && chosen.last().is_some();
    let players = is_filtered.then(|| {
        let mut players = vec![false; opened.recording.names().len()];
        chosen
            .players()
            .for_each(|player| players[player.index()] = true);
        players
    });
    let order = Order {
        detail: settings.detail,
        reach: settings.reach,
        choice: Choice { time, players },
    };
    workshop.bypass_change_detection().order(order, &opened);
}

/// Tells the shader where the voxels are and how to show them.
fn show_voxels(
    settings: Res<Settings>,
    built: Option<Res<Built>>,
    opened: Option<Res<recording::Opened>>,
    playback: Res<Playback>,
    land: Res<Land>,
    view: Single<(&Camera, &mut Rays, &mut Look, &mut Rest), With<View>>,
) {
    let (camera, mut rays, mut look, mut rest) = view.into_inner();
    let is_flat = camera::is_flat(camera);
    look.set_if_neq(if is_flat { Look::Flat } else { settings.look });
    // While new voxels arrive all the time, the light would change with each of them.
    let is_growing =
        settings.grows && playback.is_playing || opened.is_some_and(|opened| opened.live.is_some());
    rest.voxel_frames = if is_growing { 0 } else { look.frames() };
    let shape = built.map_or_else(Rays::default, |built| built.rays(is_flat));
    if !settings.has_voxels {
        // The pass still draws the map, but no ray finds anything in an empty box.
        *rays = Rays {
            blocks: UVec3::ZERO,
            least: f32::MAX,
            sun: land.sun(),
            film: land.film(),
            fog: FOG,
            ..shape
        };
        return;
    }
    *rays = Rays {
        least: level(settings.least),
        sun: land.sun(),
        film: land.film(),
        fog: FOG,
        deep: settings.reach as f32 * shape.voxel,
        ..shape
    };
}
