//! Opens recordings, and shows what the workshop made of them.

use std::sync::Arc;

use bevy::prelude::*;
use bevy::render::renderer::{RenderDevice, RenderQueue};
use lycan_recording::Moment;
use lycan_render::Textures;

use crate::camera::{Move, Pilot, Stir};
use crate::objects::remote::Remote;
use crate::people::Chosen;
use crate::picture::Painter;
use crate::playback::Playback;
use crate::recording::Opened;
use crate::settings::{Settings, Viewpoint};
use crate::status::Status;
use crate::voxels;
use crate::wake::Wake;
use crate::workshop::{News, Places, Source, Workshop};

/// Says what to do when there is nothing to open.
pub(crate) const NOTHING: &str =
    "There are no recordings yet. Press R to start one, or L to watch the running game.";

/// Asks to open a recording.
#[derive(Debug, Message)]
pub(crate) struct Open(pub(crate) Source);

/// Shows nothing any more, because no recording is left.
pub(crate) fn close(world: &mut World) {
    world.remove_resource::<Workshop>();
    world.remove_resource::<Places>();
    world.remove_resource::<Opened>();
    voxels::clear(world);
    world.insert_resource(Remote::default());
    world.insert_resource(Status::Problem(NOTHING.to_owned()));
}

/// Shows neither a recording nor the running game any more, until another one is opened.
fn leave(world: &mut World) {
    voxels::clear(world);
    world.remove_resource::<Places>();
    world.remove_resource::<Opened>();
    let mut painters = world.query_filtered::<Entity, With<Painter>>();
    let painters: Vec<_> = painters.iter(world).collect();
    for painter in painters {
        world.despawn(painter);
    }
}

/// Starts to read a recording.
pub(crate) fn open(
    mut commands: Commands,
    mut asked: MessageReader<Open>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    wake: Option<Res<Wake>>,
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
            commands.queue(leave);
            "Looking for the game"
        }
        _ => "Opening the recording",
    };
    *status = Status::Working(text.to_owned());
    // The game goes back to how it was when something else is shown.
    commands.insert_resource(Remote::default());
    commands.insert_resource(Workshop::open(
        source.clone(),
        device.clone(),
        queue.clone(),
        wake,
    ));
}

/// Is a problem that the user gets to see once something is open, because opening has notes of its own.
#[derive(Debug, Default, Resource)]
pub(crate) struct Worry(pub(crate) Option<String>);

/// Takes what the background thread finished.
#[expect(
    clippy::too_many_arguments,
    reason = "Bevy gives systems everything they use as a parameter"
)]
pub(crate) fn receive(
    mut commands: Commands,
    workshop: Option<ResMut<Workshop>>,
    mut settings: ResMut<Settings>,
    mut playback: ResMut<Playback>,
    mut chosen: ResMut<Chosen>,
    mut stir: ResMut<Stir>,
    mut pilot: ResMut<Pilot>,
    mut status: ResMut<Status>,
    places: Option<Res<Places>>,
    painters: Query<Entity, With<Painter>>,
    mut moves: MessageWriter<Move>,
    mut is_framed: Local<bool>,
    mut remote: ResMut<Remote>,
    mut worry: ResMut<Worry>,
) {
    let Some(mut workshop) = workshop else {
        return;
    };
    while let Some(news) = workshop.bypass_change_detection().news() {
        match news {
            News::Opened(opened) => {
                *status = worry.0.take().map_or(Status::Idle, Status::Problem);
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
                commands.queue(voxels::clear);
                commands.remove_resource::<Places>();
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
            News::Game(game) => remote.meet(game),
            News::Waiting(text) => *status = Status::Working(text),
            News::Failed(why) => *status = Status::Problem(why),
            News::NotOpened(why) => {
                *status = Status::Problem(why);
                commands.queue(|world: &mut World| {
                    let opened = world.get_resource::<Opened>();
                    // Nobody follows the game any more, and its last moment would look like now.
                    if opened.is_some_and(|opened| opened.live.is_some()) {
                        leave(world);
                    }
                });
            }
            News::Found(found) => {
                let is_known = |places: &Res<Places>| Arc::ptr_eq(&places.0, &found.0);
                if !std::mem::replace(&mut *is_framed, true) {
                    *pilot = pilot.start_over();
                    moves.write(Move::Start);
                } else if playback.is_live
                    && pilot.shows_everything
                    && settings.viewpoint == Viewpoint::Free
                    && !places.as_ref().is_some_and(is_known)
                {
                    // The running game reaches more of the map over time.
                    moves.write(Move::Everything);
                }
                commands.insert_resource(found);
            }
            News::Built(built) => {
                stir.0 = true;
                commands.insert_resource::<Textures>(built.textures.clone());
                commands.insert_resource(*built);
            }
        }
    }
}
