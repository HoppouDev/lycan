//! Reads the map of the recording and its characters, and says how much of the map is shown.

use std::mem;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Mutex, PoisonError};
use std::thread;

use bevy::prelude::*;
use lycan_map::{FetchError, Map, Species, Wardrobe};
use lycan_recording::UnixTime;
use lycan_render::{Cast, Character, Costumes, Land, MapSystems, Ready, Repaint, Scenery, Shadows};

use crate::objects::remote::Remote;
use crate::recording::Opened;
use crate::settings::{Settings, TextureQuality};
use crate::status::Status;
use crate::wake::Wake;

/// Adds everything that reads maps and moves what is on them.
#[derive(Debug)]
pub(crate) struct ReadingPlugin;

impl Plugin for ReadingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Reading>()
            .init_resource::<Fitting>()
            .init_resource::<Taming>()
            .add_systems(
                Update,
                (open, receive, choose, fit, tame, repaint)
                    .chain()
                    .before(MapSystems::Place),
            );
    }
}

/// Says that the addon is copied, which happens only once.
const PREPARING: &str = "Preparing Mouse Fishing for the first time";

/// Tells how far the thread is that reads a map.
enum News {
    Note(Status),
    /// Is the map, which comes last.
    Read(Result<Box<Ready>, Missing>),
}

/// Is why there is no map.
#[derive(Clone, Copy, Debug)]
enum Missing {
    NotHere,
    Broken,
}

/// Says what is shown, which is the time of its first capture and the process of the running game.
type Origin = (UnixTime, Option<u32>);

/// Is the map that a thread reads, or that was read last.
#[derive(Debug, Default, Resource)]
pub(crate) struct Reading {
    /// Is the name of the map, also while it is read or missing.
    name: String,
    /// Is what was shown when the version was looked up last.
    origin: Origin,
    /// Is the version of the files that were read, if Steam knows it.
    version: Option<String>,
    textures: TextureQuality,
    /// Is only there while the map is read, and is never locked for long.
    news: Option<Mutex<Receiver<News>>>,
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

    /// Returns whether this map was read from the newest files.
    ///
    /// Steam updates them before a game starts, so only another game or recording asks for the version.
    fn is_newest(
        &mut self,
        name: &str,
        origin: Origin,
        version: impl FnOnce() -> Option<String>,
    ) -> bool {
        let is_same = mem::replace(&mut self.origin, origin) == origin;
        self.name == name && (is_same || self.version == version())
    }

    /// Returns the map once after it was read, and notes why if there is none.
    fn take(&mut self, mut say: impl FnMut(Status)) -> Option<Box<Ready>> {
        let news = self.news.as_mut()?.get_mut();
        let news = news.unwrap_or_else(PoisonError::into_inner);
        let ready = loop {
            match news.try_recv() {
                Err(TryRecvError::Empty) => return None,
                // The thread ended early, so something is wrong with the files.
                Err(TryRecvError::Disconnected) => break Err(Missing::Broken),
                Ok(News::Note(note)) => say(note),
                Ok(News::Read(ready)) => break ready,
            }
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
    (mut land, mut cast): (ResMut<Land>, ResMut<Cast>),
    (mut fitting, mut taming): (ResMut<Fitting>, ResMut<Taming>),
    (opened, settings, remote): (Option<Res<Opened>>, Res<Settings>, Res<Remote>),
    wake: Option<Res<Wake>>,
) {
    let Some(opened) = opened else {
        return;
    };
    let (name, origin) = (opened.map_name(), (opened.begin, remote.process()));
    let version = || lycan_map::version(name);
    if (reading.bypass_change_detection()).is_newest(name, origin, version) {
        return;
    }
    land.clear(&mut commands);
    // Another map has characters of its own, also when the last ones are still read.
    cast.clear();
    *fitting = Fitting::default();
    *taming = Taming::default();
    let (sender, news) = mpsc::channel();
    let textures = settings.textures;
    *reading = Reading {
        name: name.to_owned(),
        origin,
        // An update while the map is read counts as a newer one later.
        version: version(),
        textures,
        news: Some(Mutex::new(news)),
        missing: None,
    };
    let (name, wake) = (name.to_owned(), wake.map(|wake| wake.clone()));
    thread::spawn(move || {
        // Nobody waits any more when another map was opened meanwhile.
        let tell = |news| {
            let _ = sender.send(news);
            if let Some(Wake(wake)) = &wake {
                wake();
            }
        };
        prepare(&name, |note| tell(News::Note(note)));
        tell(News::Read(read(&name, textures).map(Box::new)));
    });
}

/// Makes sure that there is a copy of the addon with this map, and says what goes on.
fn prepare(name: &str, say: impl Fn(Status)) {
    let begin = || say(Status::Working(PREPARING.to_owned()));
    let Err(e) = lycan_map::fetch(name, begin) else {
        return;
    };
    warn!("Can't keep the addon: {e}");
    // Everything is still there in Steam's folder, and may only look a bit different.
    say(Status::Problem(match e {
        FetchError::Other(_) => format!(
            "Steam updated Mouse Fishing, so some things may be wrong here. To get the version that fits, open steam://nav/console and enter: {}",
            lycan_map::console_command()
        ),
        e => format!(
            "Can't keep Mouse Fishing as it is now: {e}. The next update may change what is shown."
        ),
    }));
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
fn receive(mut reading: ResMut<Reading>, mut land: ResMut<Land>, mut status: ResMut<Status>) {
    let reading = reading.bypass_change_detection();
    let ready = reading.take(|note| *status = note);
    if !reading.is_going_on() && *status == Status::Working(PREPARING.to_owned()) {
        *status = Status::Idle;
    }
    if let Some(ready) = ready {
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

/// Reads the wardrobe of the map once there are players, because it needs much memory.
fn fit(
    mut fitting: ResMut<Fitting>,
    mut cast: ResMut<Cast>,
    (reading, settings): (Res<Reading>, Res<Settings>),
    characters: Query<&Character>,
    wake: Option<Res<Wake>>,
) {
    if let Some(news) = &mut fitting.news {
        let news = news.get_mut().unwrap_or_else(PoisonError::into_inner);
        match news.try_recv() {
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => {}
            Ok(costumes) => cast.show(costumes),
        }
        fitting.news = None;
    }
    let has_players = characters.iter().any(|one| one.species == Species::Mouse);
    if !has_players || fitting.name == reading.name {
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
        if let Some(costumes) = read_wardrobe(&name, textures, Species::Mouse) {
            // Nobody waits any more when the program ends meanwhile.
            let _ = sender.send(costumes);
        }
        drop(sender);
        if let Some(Wake(wake)) = wake {
            wake();
        }
    });
}

/// Are the wardrobes of animals that a thread reads, or that were read last.
#[derive(Debug, Default, Resource)]
pub(crate) struct Taming {
    /// Is the name of their map.
    name: String,
    textures: TextureQuality,
    /// Says whether a thread has read them or does so now.
    is_known: bool,
    /// Is only there while some are missing, and is never locked for long.
    news: Option<Mutex<Receiver<Costumes>>>,
}

impl Taming {
    /// Returns whether some animals are not there yet.
    pub(crate) fn is_going_on(&self) -> bool {
        self.news.is_some()
    }
}

/// Reads the wardrobes of all animals once the map is there, and again with other textures.
fn tame(
    mut taming: ResMut<Taming>,
    mut cast: ResMut<Cast>,
    (reading, settings): (Res<Reading>, Res<Settings>),
    wake: Option<Res<Wake>>,
) {
    let (name, textures) = (&reading.name, settings.textures);
    if taming.name != *name || taming.textures != textures {
        *taming = Taming {
            name: name.clone(),
            textures,
            ..default()
        };
    }
    if let Some(news) = &mut taming.news {
        let news = news.get_mut().unwrap_or_else(PoisonError::into_inner);
        let is_done = loop {
            match news.try_recv() {
                Ok(costumes) => cast.show(costumes),
                Err(e) => break e == TryRecvError::Disconnected,
            }
        };
        if is_done {
            taming.news = None;
        }
    }
    if taming.is_known || name.is_empty() || reading.is_going_on() || reading.missing.is_some() {
        return;
    }
    let (sender, news) = mpsc::channel();
    taming.is_known = true;
    taming.news = Some(Mutex::new(news));
    let (name, wake) = (name.clone(), wake.map(|wake| wake.clone()));
    thread::spawn(move || {
        for species in Species::ANIMALS {
            let costumes = read_wardrobe(&name, textures, species);
            // Nobody waits any more after another map or other textures.
            if costumes.is_some_and(|costumes| sender.send(costumes).is_err()) {
                return;
            }
            if let Some(Wake(wake)) = &wake {
                wake();
            }
        }
        drop(sender);
        if let Some(Wake(wake)) = wake {
            wake();
        }
    });
}

/// Reads everything that characters of a species on a map can wear, or notes why there is nothing.
fn read_wardrobe(map: &str, textures: TextureQuality, species: Species) -> Option<Costumes> {
    let [_, most] = textures.most();
    let wardrobe = Wardrobe::open_animal(map, most, species)
        .inspect_err(|e| warn!("Can't read the characters of {map} ({species:?}): {e}"))
        .ok()??;
    for problem in &wardrobe.problems {
        warn!("A part of the characters of {map} ({species:?}) is missing: {problem}");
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
    let (version, wake) = (reading.version.clone(), wake.map(|wake| wake.clone()));
    thread::spawn(move || {
        let [map, clothes] = textures.most();
        // Those of an update have another order, and come with the whole map later.
        let parts = parts.map(|part| part && lycan_map::version(&name) == version);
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

/// Shows as much of the map as the settings ask for, with their shadows.
fn choose(settings: Res<Settings>, mut scenery: ResMut<Scenery>, mut shadows: ResMut<Shadows>) {
    shadows.set_if_neq(settings.shadows);
    scenery.set_if_neq(match (settings.has_map, settings.cuts_trees) {
        (false, _) => Scenery::Hidden,
        (true, true) => Scenery::Cut,
        (true, false) => Scenery::Whole,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Returns a map that was read for the game with a process.
    fn reading(process: u32) -> Reading {
        Reading {
            name: "pond".to_owned(),
            origin: (UnixTime::from_millis(5), Some(process)),
            version: Some("70".to_owned()),
            ..default()
        }
    }

    #[test]
    fn a_map_is_read_again_after_an_update() {
        let (old, new) = (|| Some("70".to_owned()), || Some("71".to_owned()));
        let origin = |process| (UnixTime::from_millis(5), process);
        // The live view goes on with the same beginning after the game started again.
        assert!(reading(1).is_newest("pond", origin(Some(2)), old));
        assert!(!reading(1).is_newest("pond", origin(Some(2)), new));
        let other = (UnixTime::from_millis(9), Some(1));
        assert!(reading(1).is_newest("pond", other, old));
        assert!(!reading(1).is_newest("pond", other, new));
        assert!(!reading(1).is_newest("city", origin(Some(1)), old));
    }

    #[test]
    fn a_growing_live_view_never_asks_for_the_version() {
        let never = || unreachable!("nothing else was opened");
        let mut reading = reading(1);
        assert!(reading.is_newest("pond", (UnixTime::from_millis(5), Some(1)), never));
        let later = (UnixTime::from_millis(5), Some(2));
        assert!(reading.is_newest("pond", later, || Some("70".to_owned())));
        assert!(reading.is_newest("pond", later, never));
    }
}
