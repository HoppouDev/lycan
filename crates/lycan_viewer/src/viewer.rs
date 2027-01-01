//! Shows a recording in 3D, and changes with the settings and the moment.

use std::path::Path;

use bevy::camera_controller::pan_orbit_camera::controller::MinimalPanOrbitCameraPlugin;
use bevy::camera_controller::pan_orbit_camera::prelude::PanOrbitCamera;
use bevy::prelude::*;
use lycan::session::Session;
use lycan_recording::folder;
use lycan_recording::format::RECORDINGS;
use lycan_render::{MapSystems, RenderPlugin};

use crate::camera::{self, Click, Drive, Flight, Middle, Motion, Move, Pilot, Room, Stir, Touch};
use crate::clock;
use crate::figures;
use crate::figures::dandelions::Flights;
use crate::figures::dew::Dew;
use crate::figures::keepers::Attentions;
use crate::figures::things::Swings;
use crate::interface::parts::marks::Mouse;
use crate::map::ReadingPlugin;
use crate::objects::handles::{self, Handles};
use crate::objects::remote::{self, Remote};
use crate::objects::{self, Edit, Inspector};
use crate::opening::{self, NOTHING, Open};
use crate::people::{self, Chosen, Crowd, Now};
use crate::picture::{self, Painter, Saved, TakePicture};
use crate::playback::{self, Playback};
use crate::recording::MapChoice;
use crate::settings::Settings;
use crate::status::Status;
use crate::voxels;
use crate::weather;
use crate::workshop::Source;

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

/// Adds everything that systems share.
fn add_resources(app: &mut App) {
    app.init_resource::<Status>()
        .init_resource::<Settings>()
        .init_resource::<Playback>()
        .init_resource::<Crowd>()
        .init_resource::<Chosen>()
        .init_resource::<Inspector>()
        .init_resource::<Handles>()
        .init_resource::<Mouse>()
        .init_resource::<Now>()
        .init_resource::<Pilot>()
        .init_resource::<Drive>()
        .init_resource::<Flight>()
        .init_resource::<Stir>()
        .init_resource::<Motion>()
        .init_resource::<Room>()
        .init_resource::<Dew>()
        .init_resource::<Flights>()
        .init_resource::<Attentions>()
        .init_resource::<Swings>()
        .init_resource::<Middle>()
        .init_resource::<Saved>()
        .init_resource::<Remote>()
        .add_message::<Open>()
        .add_message::<TakePicture>()
        .add_message::<Move>()
        .add_message::<Edit>()
        .add_message::<Touch>()
        .add_message::<Click>();
}

impl Plugin for ViewerPlugin {
    fn build(&self, app: &mut App) {
        add_resources(app);
        app.add_plugins((MinimalPanOrbitCameraPlugin, RenderPlugin, ReadingPlugin))
            .init_gizmo_group::<handles::Lines>()
            .add_systems(
                Startup,
                (figures::prepare, figures::trails::prepare, handles::prepare),
            )
            .add_systems(
                PreUpdate,
                // The camera leaves alone what a handle takes.
                (handles::drag, camera::steer)
                    .chain()
                    .before(PanOrbitCamera::update_camera_positions),
            )
            .add_systems(Update, camera::smooth)
            .add_systems(Update, objects::edit.before(MapSystems::Place))
            .add_systems(
                Update,
                figures::things::carry
                    .after(playback::play)
                    .before(figures::move_figures)
                    .before(MapSystems::Place),
            )
            .add_systems(
                Update,
                (
                    (opening::open, opening::receive).chain(),
                    picture::finish,
                    // A picture shows a single moment, so nothing goes on until it is taken.
                    (
                        playback::play,
                        people::crowd::look,
                        weather::follow.after(MapSystems::Place),
                    )
                        .chain()
                        .run_if(not(any_with_component::<Painter>)),
                    figures::watch::watch,
                    (
                        figures::move_figures,
                        figures::dandelions::fly,
                        figures::act::act,
                        figures::keepers::arrive,
                        figures::keepers::attend,
                        figures::animals::roam,
                        figures::reel::play,
                        figures::swing::swing,
                        figures::gear::hold,
                        figures::wake::leave,
                        figures::dew::drink,
                        figures::dandelions::grow,
                        figures::fireworks::hold,
                        figures::effects::stir,
                    )
                        .chain(),
                    figures::hide,
                    (
                        camera::make_room,
                        camera::plan,
                        camera::drive,
                        camera::follow,
                        camera::glide,
                    )
                        .chain(),
                    people::now::look,
                    picture::start,
                    voxels::hide,
                    voxels::order.run_if(not(any_with_component::<Painter>)),
                    voxels::show,
                    figures::trails::draw_trails,
                    (
                        objects::forget,
                        objects::mark.run_if(not(any_with_component::<Painter>)),
                        handles::show,
                        remote::follow,
                    )
                        .chain(),
                )
                    .chain(),
            )
            .add_systems(
                PostUpdate,
                (picture::go_on, camera::rest, clock::flow)
                    .chain()
                    .after(TransformSystems::Propagate)
                    .after(MapSystems::Aim)
                    .before(MapSystems::Rest),
            )
            .add_systems(Last, camera::measure);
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
