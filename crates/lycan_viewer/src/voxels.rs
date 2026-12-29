//! Orders voxels while they are shown, and says how the view shows them.

use std::thread;

use bevy::prelude::*;
use lycan_recording::Moment;
use lycan_render::{Land, Look, Rays, Rest, Textures};
use lycan_volume::{Choice, SCALE, level};

use crate::people::Chosen;
use crate::playback::Playback;
use crate::recording::Opened;
use crate::settings::Settings;
use crate::view::{Dimensions, View};
use crate::workshop::{Built, Order, Workshop};

/// Is how much light a meter of the hottest fog holds back.
const FOG: f32 = 8.0;
/// Is how often growing voxels are built in a second, which leaves some of the processor to games.
const GROWTHS: f32 = 4.0;

/// Lets go of all voxels, which take most of the memory.
pub(crate) fn clear(world: &mut World) {
    world.remove_resource::<Textures>();
    world.init_resource::<Textures>();
    if let Some(built) = world.remove_resource::<Built>() {
        // Giving back this much takes longer than a frame.
        thread::spawn(move || drop(built));
    }
}

/// Lets go of voxels that are not shown any more.
pub(crate) fn hide(mut commands: Commands, settings: Res<Settings>, built: Option<Res<Built>>) {
    if built.is_some() && !settings.has_voxels {
        commands.queue(clear);
    }
}

/// Orders the voxels that the settings ask for, or none while they are hidden.
pub(crate) fn order(
    workshop: Option<ResMut<Workshop>>,
    opened: Option<Res<Opened>>,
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
    let order = settings.has_voxels.then(|| Order {
        detail: settings.detail,
        reach: settings.reach,
        choice: Choice { time, players },
    });
    workshop.bypass_change_detection().order(order, &opened);
}

/// Tells the shader where the voxels are and how to show them.
pub(crate) fn show(
    settings: Res<Settings>,
    built: Option<Res<Built>>,
    opened: Option<Res<Opened>>,
    playback: Res<Playback>,
    land: Res<Land>,
    view: Single<(&Camera, &mut Rays, &mut Look, &mut Rest), With<View>>,
) {
    let (camera, mut rays, mut look, mut rest) = view.into_inner();
    look.set_if_neq(match Dimensions::of(camera).is_flat() {
        true => Look::Flat,
        false => settings.look,
    });
    // While new voxels arrive all the time, the light would change with each of them.
    let is_growing =
        settings.grows && playback.is_playing || opened.is_some_and(|opened| opened.live.is_some());
    rest.voxel_frames = if is_growing { 0 } else { look.frames() };
    let shape = match built.filter(|_| settings.has_voxels) {
        Some(built) => {
            let shape = built.rays(*look);
            Rays {
                least: level(settings.least),
                deep: settings.reach as f32 * shape.voxel,
                ..shape
            }
        }
        // The pass still draws the map, but no ray finds anything in an empty box.
        None => Rays {
            voxel: 1.0,
            least: f32::MAX,
            scale: SCALE,
            ..default()
        },
    };
    *rays = Rays {
        sun: land.sun(),
        film: land.film(),
        own: land.own(),
        fog: FOG,
        ..shape
    };
}
