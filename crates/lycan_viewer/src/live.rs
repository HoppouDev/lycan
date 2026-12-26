//! Follows the running game, as a recording in memory that grows.

use std::io;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::thread::{self, sleep};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use bevy::platform::collections::HashMap;
use lycan::players::Sample;
use lycan::server::Server;
use lycan::session::{Moment, SEARCH_INTERVAL, Session};
use lycan::tape::Tape;
use lycan_recording::Recording;
use lycan_recording::format::{CAPTURES, Capture, Entry, RECORDINGS};

use crate::recording::Opened;
use crate::steps::{GAP, beat};
use crate::volume::News;

/// Is the time between two looks at the game, between which people move in a line.
const INTERVAL: Duration = Duration::from_millis(50);
/// Is how far the view stays behind the game in milliseconds, which has to be longer than that so
/// that people move smoothly.
pub(crate) const DELAY: f64 = 100.0;
/// Is for how many milliseconds all captures are kept, until a summary has them.
const RECENT: u64 = 10_000;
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
/// Is the time in milliseconds between two of their captures that count, to save memory.
const STEP: u64 = 500;

/// Is what only the running game knows.
#[derive(Clone, Debug)]
pub(crate) struct Live {
    /// Is the unix time in milliseconds up to which this knows what happened.
    pub(crate) time: u64,
    /// Has the last captures, also those that came after this was summed up.
    pub(crate) recent: Arc<Mutex<Recording>>,
    /// Has the captures of earlier recordings of the map, for its voxels.
    pub(crate) older: Arc<Vec<Entry>>,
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
    pub(crate) guests: HashMap<u16, Guest>,
}

/// Is what the server knows about someone.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Guest {
    /// Is in milliseconds.
    pub(crate) ping: i32,
    /// Is the unix time in milliseconds at which they joined.
    pub(crate) joined: u64,
}

/// Returns the time since the Unix epoch.
pub(crate) fn unix_time() -> Duration {
    let time = SystemTime::now().duration_since(UNIX_EPOCH);
    time.unwrap_or_default()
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
    Capture(Vec<Entry>),
    /// Tells that nobody is there any more.
    Gone,
}

/// Follows everyone on a map.
struct Film {
    map: String,
    tape: Tape<Vec<u8>>,
    recent: Arc<Mutex<Recording>>,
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
            && film
                .seen
                .is_some_and(|seen| seen.elapsed() > 2 * Duration::from_millis(GAP))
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
        let mut tape = Tape::default();
        // Writing into memory can't fail.
        let _ = tape.player(you);
        let recordings = affordable(lycan_recording::folders(Path::new(RECORDINGS)));
        let mut older = Vec::new();
        for folder in recordings {
            // A recording that can't be read only leaves the map emptier.
            if let Ok(recording) = Recording::open(&folder) {
                let _ = add_older(&recording, map, &mut tape, &mut older);
            }
        }
        let recent = Arc::new(Mutex::new(Recording::default()));
        let summary = Summary {
            tell,
            map: map.to_owned(),
            slots: Vec::new(),
            names: Vec::new(),
            older: Arc::new(older),
            recent: Arc::clone(&recent),
            server: None,
            time: 0,
            is_open: false,
            is_stale: false,
            unread: Weak::new(),
        };
        let (reports, reported) = mpsc::channel();
        thread::spawn(move || summary.write(&reported));
        Film {
            map: map.to_owned(),
            tape,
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
        // Writing into memory can't fail.
        let _ = self.tape.add(now, samples);
        let slots = self.tape.take();
        let mut recent = self.recent.lock().unwrap_or_else(PoisonError::into_inner);
        // These are whole captures.
        let _ = recent.push(&slots);
        recent.forget_before((now.as_millis() as u64).saturating_sub(RECENT));
        drop(recent);
        self.seen = Some(Instant::now());
        if self.tape.names().len() != self.named {
            self.named = self.tape.names().len();
            self.report(Report::Names(self.tape.names().to_vec()))?;
        }
        self.report(Report::Capture(slots))?;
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
        let guests = server.connections.iter().filter_map(|connection| {
            let sample = samples.get(connection.player?)?;
            let player = self.tape.player(&sample.name).ok()?;
            let guest = Guest {
                ping: connection.ping,
                joined: connection.joined.as_millis() as u64,
            };
            Some((u16::try_from(player).ok()?, guest))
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
    slots: Vec<Entry>,
    names: Vec<String>,
    older: Arc<Vec<Entry>>,
    recent: Arc<Mutex<Recording>>,
    server: Option<Place>,
    /// Is the unix time in milliseconds up to which it knows what happened.
    time: u64,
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
                self.time = unix_time().as_millis() as u64;
                self.is_stale = true;
            }
            Report::Capture(slots) => {
                let Some(first) = slots.first() else {
                    return;
                };
                let capture: &Capture = bytemuck::cast_ref(first);
                // Only one capture of each beat is kept for long, to save memory.
                if beat(capture.unix_ms) > beat(self.time) {
                    self.time = capture.unix_ms;
                    self.slots.extend(slots);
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
        let recording = Recording::new(self.slots.clone(), self.names.clone(), maps);
        let opened = recording.and_then(|recording| {
            // A new map starts a new film, so there is only one.
            Opened::new(PathBuf::new(), Arc::new(recording), 0, Some(live))
        });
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

/// Adds the captures of a map, with the ids that players have on the tape.
fn add_older(
    recording: &Recording,
    map: &str,
    tape: &mut Tape<Vec<u8>>,
    older: &mut Vec<Entry>,
) -> io::Result<()> {
    let Some(map) = recording.maps().iter().position(|name| name == map) else {
        return Ok(());
    };
    let ids: Vec<usize> = (recording.names().iter())
        .map(|name| tape.player(name))
        .collect::<io::Result<_>>()?;
    let mut last = 0;
    for index in 0..recording.len() {
        let (capture, entries) = recording.capture(index);
        if capture.map as usize != map || capture.unix_ms.saturating_sub(last) < STEP {
            continue;
        }
        last = capture.unix_ms;
        let entries = entries.iter().filter_map(|entry| {
            let player = *ids.get(usize::try_from(entry.player).ok()?)? as i32;
            Some(Entry { player, ..*entry })
        });
        // A recording that was cut off can miss a name, and then there are fewer.
        let entries: Vec<Entry> = entries.collect();
        older.push(bytemuck::cast(Capture {
            players: entries.len() as u32,
            map: 0,
            ..*capture
        }));
        older.extend(entries);
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use bevy::math::Vec3;

    use super::*;
    use crate::playback::everyone;
    use crate::steps::tests::recording;

    /// Returns a running game with these recent captures.
    pub(crate) fn live(recent: &[(u64, u32, &[(i32, Vec3)])]) -> Live {
        Live {
            time: 0,
            recent: Arc::new(Mutex::new(recording(recent))),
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
            time: 1050,
            ..live(&captures[1..])
        };
        let opened = Opened::new(PathBuf::new(), summed, 0, Some(game)).unwrap();
        assert_eq!(opened.captures().len(), 4);
        for (moment, x) in [(25.0, 0.5), (75.0, 1.5), (125.0, 2.5), (150.0, 3.0)] {
            let place = everyone(&opened, moment)[0].place;
            assert!((place.x - x).abs() < 1e-3, "{place} at {moment}");
        }
        assert_eq!((opened.edge(), opened.known(150.0)), (150.0, 50));
    }

    #[test]
    fn earlier_captures_get_the_ids_of_the_tape_and_only_count_on_the_same_map() {
        let here = [(0, Vec3::ZERO), (4, Vec3::ONE)];
        let earlier = recording(&[
            (1000, 0, &here),
            (1100, 0, &here),
            (1500, 0, &here),
            (2000, 1, &here),
        ]);
        let mut tape = Tape::default();
        tape.player("You").unwrap();
        let mut older = Vec::new();
        add_older(&earlier, &earlier.maps()[0], &mut tape, &mut older).unwrap();
        let read = Recording::new(older, Vec::new(), Vec::new()).unwrap();
        let captures = (0..read.len()).map(|index| read.capture(index));
        let times: Vec<u64> = captures.map(|(capture, _)| capture.unix_ms).collect();
        assert_eq!(times, [1000, 1500]);
        let ids: Vec<i32> = read.capture(0).1.iter().map(|entry| entry.player).collect();
        // The tape knew one name before, and got all names of the recording after it.
        assert_eq!(ids, [1, 5]);
        add_older(&earlier, "elsewhere", &mut tape, &mut Vec::new()).unwrap();
    }

    #[test]
    fn people_are_gone_when_the_game_closed() {
        let still = [(0, Vec3::ZERO)];
        let captures = [(1000, 0, &still[..]), (1250, 0, &still[..])];
        let open = |time| {
            let live = Live { time, ..live(&[]) };
            Opened::new(
                PathBuf::new(),
                Arc::new(recording(&captures)),
                0,
                Some(live),
            )
            .unwrap()
        };
        let people = |opened: &Opened| {
            // The game was played long ago, so this is the last moment.
            everyone(opened, opened.edge()).len()
        };
        assert_eq!(people(&open(1250)), 1);
        assert_eq!(people(&open(4000)), 0);
    }
}
