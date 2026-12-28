//! Reads the map of the recording, and says how much of it is shown.

use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Mutex, PoisonError};
use std::thread;

use bevy::prelude::*;
use lycan_map::Map;

use crate::camera::{self, View};
use crate::picture::Painter;
use crate::recording::Opened;
use crate::render::Rest;
use crate::render::map::land::Land;
use crate::render::map::ready::Ready;
use crate::render::map::{MapSystems, Scenery};
use crate::settings::Settings;
use crate::stage::Wake;

/// Adds everything that reads maps and moves what is on them.
#[derive(Debug)]
pub(crate) struct ReadingPlugin;

impl Plugin for ReadingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Reading>()
            .add_systems(
                Update,
                (open, receive, choose).chain().before(MapSystems::Place),
            )
            .add_systems(PostUpdate, flow.after(camera::rest));
    }
}

/// Is why there is no map.
#[derive(Clone, Copy, Debug)]
enum Missing {
    NotHere,
    Broken,
}

/// Is the map that a thread reads, or that was read last.
#[derive(Debug, Default, Resource)]
pub(crate) struct Reading {
    /// Is the name of the map, also while it is read or missing.
    name: String,
    /// Is only there while the map is read, and is never locked for long.
    news: Option<Mutex<Receiver<Result<Box<Ready>, Missing>>>>,
    missing: Option<Missing>,
}

impl Reading {
    /// Returns whether the map is not there yet.
    pub(crate) fn is_going_on(&self) -> bool {
        self.news.is_some()
    }

    /// Returns why there is no map, or an empty text.
    pub(crate) fn problem(&self) -> &'static str {
        match self.missing {
            None => "",
            Some(Missing::NotHere) => "Its files are not on this computer",
            Some(Missing::Broken) => "Its files can't be read",
        }
    }

    /// Returns the map once after it was read, and notes why if there is none.
    fn take(&mut self) -> Option<Box<Ready>> {
        let news = self.news.as_mut()?.get_mut();
        let ready = match news.unwrap_or_else(PoisonError::into_inner).try_recv() {
            Err(TryRecvError::Empty) => return None,
            // The thread ended early, so something is wrong with the files.
            Err(TryRecvError::Disconnected) => Err(Missing::Broken),
            Ok(ready) => ready,
        };
        self.news = None;
        self.missing = ready.as_ref().err().copied();
        ready.ok()
    }
}

/// Starts to read the map of a recording, unless it is there already.
fn open(
    mut commands: Commands,
    mut reading: ResMut<Reading>,
    mut land: ResMut<Land>,
    opened: Option<Res<Opened>>,
    wake: Option<Res<Wake>>,
) {
    let Some(opened) = opened.filter(|opened| opened.is_changed()) else {
        return;
    };
    let name = opened.map_name();
    if reading.name == name {
        return;
    }
    land.clear(&mut commands);
    let (sender, news) = mpsc::channel();
    *reading = Reading {
        name: name.to_owned(),
        news: Some(Mutex::new(news)),
        missing: None,
    };
    let (name, wake) = (name.to_owned(), wake.map(|wake| wake.clone()));
    thread::spawn(move || {
        // Nobody waits any more when another map was opened meanwhile.
        let _ = sender.send(read(&name).map(Box::new));
        if let Some(Wake(wake)) = wake {
            wake();
        }
    });
}

/// Reads a map, or returns why there is none.
fn read(name: &str) -> Result<Ready, Missing> {
    match Map::open(name) {
        Ok(Some(map)) => {
            for problem in &map.problems {
                warn!("A part of the map {name} is missing: {problem}");
            }
            Ok(Ready::new(map))
        }
        Ok(None) => Err(Missing::NotHere),
        Err(e) => {
            warn!("Can't read the map {name}: {e}");
            Err(Missing::Broken)
        }
    }
}

/// Shows a map that was read meanwhile.
fn receive(mut reading: ResMut<Reading>, mut land: ResMut<Land>) {
    if let Some(ready) = reading.bypass_change_detection().take() {
        land.show(ready);
    }
}

/// Shows as much of the map as the settings ask for.
fn choose(settings: Res<Settings>, mut scenery: ResMut<Scenery>) {
    if settings.is_changed() {
        *scenery = match (settings.has_map, settings.cuts_trees) {
            (false, _) => Scenery::Hidden,
            (true, true) => Scenery::Cut,
            (true, false) => Scenery::Whole,
        };
    }
}

/// Lets water flow and wind blow while the window has the focus.
///
/// Both follow the clock that Bevy sends to all shaders, because changing materials would make
/// Bevy prepare all of their copies again.
/// Nothing may move while a picture is painted, because it is an average of many frames.
fn flow(
    mut time: ResMut<Time<Virtual>>,
    view: Single<&Rest, With<View>>,
    painters: Query<(), With<Painter>>,
) {
    match view.is_live && painters.is_empty() {
        true => time.unpause(),
        false => time.pause(),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bevy::time::{TimePlugin, TimeUpdateStrategy};

    use super::*;

    /// Returns how many seconds the wind blows in frames that each take this long.
    fn wind_after(rest: Rest, frames: u32, frame: Duration) -> f32 {
        let mut app = App::new();
        app.add_plugins(TimePlugin)
            .insert_resource(TimeUpdateStrategy::ManualDuration(frame))
            .add_systems(PostUpdate, flow);
        app.world_mut().spawn((View, rest));
        // The clock only stands still after a first frame.
        app.update();
        // This is what Bevy sends to the shaders.
        let now = |app: &App| app.world().resource::<Time>().elapsed_secs_wrapped();
        let start = now(&app);
        (0..frames).for_each(|_| app.update());
        now(&app) - start
    }

    #[test]
    fn wind_is_as_fast_as_in_the_game_whatever_the_frame_rate_is() {
        // The clock of the game counts real seconds.
        let mut rest = Rest::new(1);
        rest.is_live = true;
        for frames in [20, 60, 180] {
            let seconds = wind_after(rest.clone(), frames * 3, Duration::from_secs(1) / frames);
            assert!((seconds - 3.0).abs() < 1e-3, "{seconds} s at {frames} Hz");
        }
    }

    #[test]
    fn nothing_moves_while_the_map_is_paused() {
        let seconds = wind_after(Rest::new(1), 60, Duration::from_millis(16));
        assert!(seconds.abs() < f32::EPSILON, "{seconds} s passed");
    }
}
