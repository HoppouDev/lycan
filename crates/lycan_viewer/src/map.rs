//! Reads the map of the recording and its characters, and says how much of the map is shown.

use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Mutex, PoisonError};
use std::thread;

use bevy::prelude::*;
use lycan_map::{Map, Wardrobe};
use lycan_render::{Cast, Character, Costumes, Land, MapSystems, Ready, Repaint, Scenery};

use crate::recording::Opened;
use crate::settings::{Settings, TextureQuality};
use crate::wake::Wake;

/// Adds everything that reads maps and moves what is on them.
#[derive(Debug)]
pub(crate) struct ReadingPlugin;

impl Plugin for ReadingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Reading>()
            .init_resource::<Fitting>()
            .add_systems(
                Update,
                (open, receive, choose, fit, repaint)
                    .chain()
                    .before(MapSystems::Place),
            );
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
    textures: TextureQuality,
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
    (mut land, mut cast, mut fitting): (ResMut<Land>, ResMut<Cast>, ResMut<Fitting>),
    (opened, settings): (Option<Res<Opened>>, Res<Settings>),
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
    // Another map has characters of its own, also when the last ones are still read.
    cast.clear();
    *fitting = Fitting::default();
    let (sender, news) = mpsc::channel();
    let textures = settings.textures;
    *reading = Reading {
        name: name.to_owned(),
        textures,
        news: Some(Mutex::new(news)),
        missing: None,
    };
    let (name, wake) = (name.to_owned(), wake.map(|wake| wake.clone()));
    thread::spawn(move || {
        // Nobody waits any more when another map was opened meanwhile.
        let _ = sender.send(read(&name, textures).map(Box::new));
        if let Some(Wake(wake)) = wake {
            wake();
        }
    });
}

/// Reads a map, or returns why there is none.
fn read(name: &str, textures: TextureQuality) -> Result<Ready, Missing> {
    let [most, _] = textures.most();
    match Map::open(name, most) {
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

/// Is the wardrobe that a thread reads, or that was read last.
#[derive(Debug, Default, Resource)]
pub(crate) struct Fitting {
    /// Is the name of its map.
    name: String,
    textures: TextureQuality,
    /// Is only there while the wardrobe is read, and is never locked for long.
    news: Option<Mutex<Receiver<Costumes>>>,
}

impl Fitting {
    /// Returns whether the wardrobe is not there yet.
    pub(crate) fn is_going_on(&self) -> bool {
        self.news.is_some()
    }
}

/// Reads the wardrobe of the map once there are characters, because it needs much memory.
fn fit(
    mut fitting: ResMut<Fitting>,
    mut cast: ResMut<Cast>,
    (reading, settings): (Res<Reading>, Res<Settings>),
    characters: Query<(), With<Character>>,
    wake: Option<Res<Wake>>,
) {
    if let Some(news) = &mut fitting.news {
        let news = news.get_mut().unwrap_or_else(PoisonError::into_inner);
        match news.try_recv() {
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => {}
            Ok(costumes) => cast.show(Box::new(costumes)),
        }
        fitting.news = None;
    }
    if characters.is_empty() || fitting.name == reading.name {
        return;
    }
    let (sender, news) = mpsc::channel();
    let (name, textures) = (reading.name.clone(), settings.textures);
    *fitting = Fitting {
        name: name.clone(),
        textures,
        news: Some(Mutex::new(news)),
    };
    let wake = wake.map(|wake| wake.clone());
    thread::spawn(move || {
        if let Some(costumes) = read_wardrobe(&name, textures) {
            // Nobody waits any more when the program ends meanwhile.
            let _ = sender.send(costumes);
        }
        drop(sender);
        if let Some(Wake(wake)) = wake {
            wake();
        }
    });
}

/// Reads everything that characters on a map can wear, or notes why there is nothing.
fn read_wardrobe(map: &str, textures: TextureQuality) -> Option<Costumes> {
    let [_, most] = textures.most();
    let wardrobe = Wardrobe::open(map, most)
        .inspect_err(|e| warn!("Can't read the characters of {map}: {e}"))
        .ok()??;
    for problem in &wardrobe.problems {
        warn!("A part of the characters of {map} is missing: {problem}");
    }
    Some(Costumes::new(wardrobe))
}

/// Are the textures that a thread reads again.
struct Repainting {
    /// Is the name of the map.
    name: String,
    textures: TextureQuality,
    /// Says whether those of the map and those of characters are read.
    parts: [bool; 2],
    news: Receiver<[Option<Repaint>; 2]>,
}

/// Replaces the textures once the settings ask for others, while everything else stays.
fn repaint(
    settings: Res<Settings>,
    (mut reading, mut fitting): (ResMut<Reading>, ResMut<Fitting>),
    (mut land, mut cast): (ResMut<Land>, ResMut<Cast>),
    wake: Option<Res<Wake>>,
    mut running: Local<Option<Repainting>>,
) {
    if let Some(job) = &*running {
        // Without any news in the end, the files are broken now, and the old textures stay.
        let [map, clothes] = match job.news.try_recv() {
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => [None, None],
            Ok(news) => news,
        };
        if job.parts[0] && reading.name == job.name {
            reading.bypass_change_detection().textures = job.textures;
            map.into_iter().for_each(|map| land.repaint(map));
        }
        if job.parts[1] && fitting.name == job.name {
            fitting.textures = job.textures;
            clothes.into_iter().for_each(|it| cast.repaint(it));
        }
        *running = None;
    }
    let textures = settings.textures;
    let is_there = |is_going_on: bool, name: &str| !is_going_on && !name.is_empty();
    let parts = [
        is_there(reading.is_going_on(), &reading.name) && reading.textures != textures,
        is_there(fitting.is_going_on(), &fitting.name) && fitting.textures != textures,
    ];
    if parts == [false; 2] {
        return;
    }
    let (sender, news) = mpsc::channel();
    let name = reading.name.clone();
    *running = Some(Repainting {
        name: name.clone(),
        textures,
        parts,
        news,
    });
    let wake = wake.map(|wake| wake.clone());
    thread::spawn(move || {
        let [map, clothes] = textures.most();
        let map = parts[0].then(|| Map::open(&name, map).ok()?);
        let clothes = parts[1].then(|| Wardrobe::open(&name, clothes).ok()?);
        // Nobody waits any more when the program ends meanwhile.
        let _ = sender.send([
            map.flatten().map(|map| Repaint::new(map.textures)),
            clothes.flatten().map(|all| Repaint::new(all.textures)),
        ]);
        drop(sender);
        if let Some(Wake(wake)) = wake {
            wake();
        }
    });
}

/// Shows as much of the map as the settings ask for.
fn choose(settings: Res<Settings>, mut scenery: ResMut<Scenery>) {
    scenery.set_if_neq(match (settings.has_map, settings.cuts_trees) {
        (false, _) => Scenery::Hidden,
        (true, true) => Scenery::Cut,
        (true, false) => Scenery::Whole,
    });
}
