//! Follows the running game, as a recording in memory that grows.

use std::io::Sink;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::thread::{self, sleep};
use std::time::{Duration, Instant};

use bevy::platform::collections::HashMap;
use lycan::clock::unix_time;
use lycan::ids::Ids;
use lycan::players::Sample;
use lycan::server::Server;
use lycan::session::{Moment, SEARCH_INTERVAL, Session};
use lycan_recording::format::{CAPTURES, RECORDINGS};
use lycan_recording::steps::{GAP, beat};
use lycan_recording::{Captures, MapId, PlayerId, Recording, UnixTime, folder};

use crate::recording::Opened;
use crate::volume::News;

/// Is the time between two looks at the game, between which people move in a line.
const INTERVAL: Duration = Duration::from_millis(50);
/// Is how far the view stays behind the game.
///
/// It has to be longer than [`INTERVAL`], so that people move smoothly.
pub(crate) const DELAY: Duration = Duration::from_millis(100);
/// Is for how long all captures are kept, until a summary has them.
const RECENT: Duration = Duration::from_secs(10);
/// Is the least time between two summaries, because each goes through everything that happened.
const REFRESH: Duration = Duration::from_millis(500);
/// Is how many times longer that is than summing up takes, which leaves the processor to the game.
const REST: u32 = 10;
/// Is the time between two looks at the server.
const SERVER: Duration = Duration::from_secs(1);
/// Is how long to wait after an error, which rarely goes away at once.
const RETRY: Duration = Duration::from_secs(5);

/// Is how many bytes of earlier recordings are read, which is about three long ones.
const MOST: u64 = 2_000_000_000;
/// Is the time between two of their captures that count, to save memory.
const STEP: Duration = Duration::from_millis(500);

/// Is what only the running game knows.
#[derive(Clone, Debug)]
pub(crate) struct Live {
    /// Is up to when this knows what happened.
    pub(crate) time: UnixTime,
    /// Has the last captures, also those that came after this was summed up.
    pub(crate) recent: Arc<Mutex<Captures>>,
    /// Has the captures of earlier recordings of the map, for its voxels.
    pub(crate) older: Arc<Captures>,
    /// Is missing when nobody else can join.
    pub(crate) server: Option<Place>,
}

/// Is dropped once the view took a summary, or does not want any more.
#[derive(Debug)]
pub(crate) struct Ticket(#[expect(dead_code, reason = "only its existence counts")] Arc<()>);

/// Is the server on which the game is played.
#[derive(Clone, Debug, Default)]
pub(crate) struct Place {
    pub(crate) name: String,
    pub(crate) most_people: i32,
    /// Counts everyone, also those who still load.
    pub(crate) people: usize,
    /// Has everyone who has a place on the map.
    pub(crate) guests: HashMap<PlayerId, Guest>,
}

/// Is what the server knows about someone.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Guest {
    pub(crate) ping: Duration,
    /// Is when they joined.
    pub(crate) joined: UnixTime,
}

/// Follows the game until `tell` returns that nobody listens any more.
pub(crate) fn follow(tell: impl Fn(News) -> ControlFlow<()> + Clone + Send + 'static) {
    let mut follower = Follower {
        tell,
        film: None,
        said: String::new(),
    };
    while follower.watch().is_continue() {
        sleep(SEARCH_INTERVAL);
    }
}

/// Tells the thread that sums up what happened.
enum Report {
    /// Has everyone's name, because someone is new.
    Names(Vec<String>),
    Server(Option<Place>),
    Capture(Captures),
    /// Tells that nobody is there any more.
    Gone,
}

/// Follows everyone on a map.
struct Film {
    map: String,
    ids: Ids<Sink>,
    recent: Arc<Mutex<Captures>>,
    reports: Sender<Report>,
    /// Counts the names that were reported.
    named: usize,
    /// Is when the server was last read.
    asked: Option<Instant>,
    /// Is when people were last seen, or missing once it was reported that they are gone.
    seen: Option<Instant>,
}

struct Follower<T> {
    tell: T,
    film: Option<Film>,
    /// Is what was said last, which spares saying it again.
    said: String,
}

impl<T: Fn(News) -> ControlFlow<()> + Clone + Send + 'static> Follower<T> {
    /// Follows a running game until it closes.
    fn watch(&mut self) -> ControlFlow<()> {
        let mut session = match Session::find() {
            Ok(session) => session,
            Err(e) => {
                return self.wait(format!(
                    "Waiting for the game: {e}. Ctrl+O opens a recording"
                ));
            }
        };
        loop {
            match session.players() {
                Ok(Moment::Playing(samples)) if self.can_add(&samples) => {
                    self.add(&session, &samples)?;
                    sleep(INTERVAL);
                }
                Ok(Moment::Closed) => return ControlFlow::Continue(()),
                Ok(Moment::Playing(_) | Moment::Searching) => {
                    let text = "Looking for you in the sandbox gamemode or Mouse Fishing";
                    self.wait(text.to_owned())?;
                    sleep(SEARCH_INTERVAL);
                }
                Err(e) => {
                    self.wait(format!("The game can't be read, trying again: {e}"))?;
                    sleep(RETRY);
                    return ControlFlow::Continue(());
                }
            }
        }
    }

    /// Returns whether these people can be added.
    ///
    /// The local player gets id 0, so a map can only start with them.
    fn can_add(&self, samples: &[Sample]) -> bool {
        let is_same = |film: &Film| film.map == samples[0].scene;
        samples[0].is_local || self.film.as_ref().is_some_and(is_same)
    }

    /// Tells what the game has to do first, and that people are gone.
    fn wait(&mut self, text: String) -> ControlFlow<()> {
        if let Some(film) = &mut self.film
            && film.seen.is_some_and(|seen| seen.elapsed() > 2 * GAP)
        {
            film.seen = None;
            film.report(Report::Gone)?;
        }
        self.say(text)
    }

    fn say(&mut self, text: String) -> ControlFlow<()> {
        if self.said != text {
            (self.tell)(News::Waiting(text.clone()))?;
            self.said = text;
        }
        ControlFlow::Continue(())
    }

    /// Adds everyone as they are now.
    fn add(&mut self, session: &Session, samples: &[Sample]) -> ControlFlow<()> {
        let map = &samples[0].scene;
        let Some(film) = self.film.as_mut().filter(|film| film.map == *map) else {
            self.say(format!("Reading earlier recordings of {map}"))?;
            // The samples are old by the time that this is done.
            self.film = Some(Film::start(map, &samples[0].name, self.tell.clone()));
            return ControlFlow::Continue(());
        };
        self.said.clear();
        film.add(session, samples)
    }
}

impl Film {
    /// Reads earlier recordings of the map, and starts a thread that sums up what happens.
    fn start(
        map: &str,
        you: &str,
        tell: impl Fn(News) -> ControlFlow<()> + Send + 'static,
    ) -> Self {
        let mut ids = Ids::default();
        // The first name always gets an id.
        let _ = ids.player(you);
        let recordings = affordable(folder::all(Path::new(RECORDINGS)));
        let mut older = Captures::default();
        for folder in recordings {
            // A recording that can't be read only leaves the map emptier.
            if let Ok(recording) = Recording::open(&folder) {
                add_older(&recording, map, &mut ids, &mut older);
            }
        }
        let recent = Arc::new(Mutex::new(Captures::default()));
        let summary = Summary {
            tell,
            map: map.to_owned(),
            captures: Captures::default(),
            names: Vec::new(),
            older: Arc::new(older),
            recent: Arc::clone(&recent),
            server: None,
            time: UnixTime::default(),
            is_open: false,
            is_stale: false,
            unread: Weak::new(),
        };
        let (reports, reported) = mpsc::channel();
        thread::spawn(move || summary.write(&reported));
        Film {
            map: map.to_owned(),
            ids,
            recent,
            reports,
            named: 0,
            asked: None,
            seen: None,
        }
    }

    fn report(&self, report: Report) -> ControlFlow<()> {
        match self.reports.send(report) {
            Ok(()) => ControlFlow::Continue(()),
            Err(_) => ControlFlow::Break(()),
        }
    }

    /// Adds everyone as they are now.
    fn add(&mut self, session: &Session, samples: &[Sample]) -> ControlFlow<()> {
        let now = unix_time();
        let mut captures = Captures::default();
        // There are far more ids than people who could ever join.
        let _ = self.ids.capture(now, samples, &mut captures);
        let mut recent = self.recent.lock().unwrap_or_else(PoisonError::into_inner);
        recent.append(&captures);
        recent.forget_before(now.before(RECENT));
        drop(recent);
        self.seen = Some(Instant::now());
        if self.ids.names().len() != self.named {
            self.named = self.ids.names().len();
            self.report(Report::Names(self.ids.names().to_vec()))?;
        }
        self.report(Report::Capture(captures))?;
        if self.asked.is_none_or(|asked| asked.elapsed() >= SERVER) {
            self.asked = Some(Instant::now());
            // Everything else works without the server.
            let server = session.server(samples).ok().flatten();
            let server = server.map(|server| self.place(&server, samples));
            self.report(Report::Server(server))?;
        }
        ControlFlow::Continue(())
    }

    /// Returns what the server knows, with the ids of players.
    fn place(&mut self, server: &Server, samples: &[Sample]) -> Place {
        let ids = self.ids.players(samples).unwrap_or_default();
        let guests = server.connections.iter().filter_map(|connection| {
            let player = *ids.get(connection.player?)?;
            let guest = Guest {
                ping: connection.ping,
                joined: connection.joined,
            };
            Some((player, guest))
        });
        Place {
            guests: guests.collect(),
            name: server.name.clone(),
            most_people: server.max_players,
            people: server.connections.len(),
        }
    }
}

/// Sums up what happened on a map since the viewer looks at it.
struct Summary<T> {
    tell: T,
    map: String,
    captures: Captures,
    names: Vec<String>,
    older: Arc<Captures>,
    recent: Arc<Mutex<Captures>>,
    server: Option<Place>,
    /// Is up to when it knows what happened.
    time: UnixTime,
    /// Is false until the first one is shown.
    is_open: bool,
    /// Is set when something happened since the last one.
    is_stale: bool,
    /// Is alive until the view took the last one, so that they never pile up in a hidden window.
    unread: Weak<()>,
}

impl<T: Fn(News) -> ControlFlow<()>> Summary<T> {
    /// Sums up all reports until none can come any more or nobody listens.
    fn write(mut self, reports: &Receiver<Report>) {
        let mut pause = REFRESH;
        let mut shown = Instant::now();
        loop {
            match reports.recv_timeout(REFRESH) {
                Ok(report) => self.add(report),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            let is_read = self.unread.strong_count() == 0;
            if self.is_stale && is_read && shown.elapsed() >= pause {
                let start = Instant::now();
                if self.show().is_break() {
                    return;
                }
                shown = Instant::now();
                pause = REFRESH.max(start.elapsed() * REST);
            }
        }
    }

    fn add(&mut self, report: Report) {
        match report {
            Report::Names(names) => self.names = names,
            Report::Server(server) => self.server = server,
            Report::Gone => {
                self.time = unix_time();
                self.is_stale = true;
            }
            Report::Capture(captures) => {
                if captures.is_empty() {
                    return;
                }
                let time = captures.get(0).0.time();
                // Only one capture of each beat is kept for long, to save memory.
                if beat(time) > beat(self.time) {
                    self.time = time;
                    self.captures.append(&captures);
                    self.is_stale = true;
                }
            }
        }
    }

    fn show(&mut self) -> ControlFlow<()> {
        self.is_stale = false;
        let live = Live {
            time: self.time,
            recent: Arc::clone(&self.recent),
            older: Arc::clone(&self.older),
            server: self.server.clone(),
        };
        let maps = vec![self.map.clone()];
        let recording = Recording::new(self.captures.clone(), self.names.clone(), maps);
        // A new map starts a new film, so there is only one.
        let opened = Opened::follow(Arc::new(recording), MapId::default(), live);
        let ticket = Arc::new(());
        self.unread = Arc::downgrade(&ticket);
        (self.tell)(match opened {
            Ok(opened) if self.is_open => News::Grown(opened, Ticket(ticket)),
            Ok(opened) => {
                self.is_open = true;
                News::Opened(opened)
            }
            Err(e) => News::Failed(format!("Can't show the game: {e}")),
        })
    }
}

/// Returns as many of the newest recordings as can be read quickly, the oldest first.
fn affordable(newest_first: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut left = MOST;
    let fits = |folder: &PathBuf| {
        let captures = folder.join(CAPTURES).metadata();
        let rest = left.checked_sub(captures.map_or(0, |captures| captures.len()));
        left = rest.unwrap_or(left);
        rest.is_some()
    };
    let mut folders: Vec<PathBuf> = newest_first.into_iter().take_while(fits).collect();
    folders.reverse();
    folders
}

/// Adds the captures of a map, with other ids for its players.
fn add_older(recording: &Recording, map: &str, ids: &mut Ids<Sink>, older: &mut Captures) {
    let Some(map) = recording.map(map) else {
        return;
    };
    let names = recording.names().iter();
    let players: Vec<Option<PlayerId>> = names.map(|name| ids.player(name).ok()).collect();
    let mut last = UnixTime::default();
    for index in 0..recording.len() {
        let (capture, entries) = recording.capture(index);
        if capture.map() != map || capture.time().since(last) < STEP {
            continue;
        }
        last = capture.time();
        // A recording that was cut off can miss a name, and then there are fewer.
        let entries = entries.iter().filter_map(|entry| {
            let player = *players.get(entry.player()?.index())?;
            Some(entry.with_player(player?))
        });
        older.push(last, MapId::default(), entries);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use bevy::math::Vec3;
    use lycan_recording::format::Entry;
    use lycan_recording::samples::{Sample, captures, recording};

    use super::*;
    use crate::playback::everyone;

    /// Returns a running game with these recent captures.
    pub(crate) fn live(recent: &[Sample<'_>]) -> Live {
        Live {
            time: UnixTime::default(),
            recent: Arc::new(Mutex::new(captures(recent))),
            older: Arc::default(),
            server: None,
        }
    }

    #[test]
    fn people_move_on_between_two_summaries() {
        let places: Vec<_> = (0..4).map(|x| [(0, Vec3::X * x as f32)]).collect();
        let captures: Vec<_> = (0..)
            .zip(&places)
            .map(|(index, place)| (1000 + index * 50, 0, &place[..]))
            .collect();
        // The summary has two of the captures, and the recent ones overlap it.
        let summed = Arc::new(recording(&captures[..2]));
        let game = Live {
            time: UnixTime::from_millis(1050),
            ..live(&captures[1..])
        };
        let opened = Opened::follow(summed, MapId::default(), game).unwrap();
        assert_eq!(opened.captures().len(), 4);
        for (millis, x) in [(25, 0.5), (75, 1.5), (125, 2.5), (150, 3.0)] {
            let place = everyone(&opened, Duration::from_millis(millis))[0].place;
            assert!((place.x - x).abs() < 1e-3, "{place} at {millis}");
        }
        assert_eq!(opened.edge(), Duration::from_millis(150));
        assert_eq!(opened.known(opened.edge()).as_millis(), 50);
    }

    #[test]
    fn earlier_captures_get_other_ids_and_only_count_on_the_same_map() {
        let here = [(0, Vec3::ZERO), (4, Vec3::ONE)];
        let earlier = recording(&[
            (1000, 0, &here),
            (1100, 0, &here),
            (1500, 0, &here),
            (2000, 1, &here),
        ]);
        let mut ids = Ids::default();
        ids.player("You").unwrap();
        let mut older = Captures::default();
        add_older(&earlier, &earlier.maps()[0], &mut ids, &mut older);
        let times = (0..older.len()).map(|index| older.get(index).0.time().as_millis());
        assert_eq!(times.collect::<Vec<_>>(), [1000, 1500]);
        let players = older.get(0).1.iter().filter_map(Entry::player);
        // One name was known before, and all names of the recording came after it.
        assert_eq!(players.collect::<Vec<_>>(), [1, 5].map(PlayerId::from));
        add_older(&earlier, "elsewhere", &mut ids, &mut older);
        assert_eq!(older.len(), 2);
    }

    #[test]
    fn people_are_gone_when_the_game_closed() {
        let still = [(0, Vec3::ZERO)];
        let captures = [(1000, 0, &still[..]), (1250, 0, &still[..])];
        let people = |time| {
            let time = UnixTime::from_millis(time);
            let live = Live { time, ..live(&[]) };
            let summed = Arc::new(recording(&captures));
            let opened = Opened::follow(summed, MapId::default(), live).unwrap();
            // The game was played long ago, so this is the last moment.
            everyone(&opened, opened.edge()).len()
        };
        assert_eq!([1250, 4000].map(people), [1, 0]);
    }
}
