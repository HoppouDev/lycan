//! Keeps up with everyone on a map of the running game.

use std::ops::ControlFlow;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use lycan::clock::unix_time;
use lycan::ids::Ids;
use lycan::players::Sample;
use lycan::server::Server;
use lycan::session::Session;
use lycan_recording::motion::Motion;
use lycan_recording::steps::GAP;
use lycan_recording::turn::upright;
use lycan_recording::{Captures, PlayerId, UnixTime};

use super::News;
use super::older::read_older;
use super::summary::Summary;
use crate::recording::{Guest, Motions, Place, Who};

/// Is for how long all captures are kept, until a summary has them.
const RECENT: Duration = Duration::from_secs(10);
/// Is the time between two looks at what rarely changes, which are the server and what people wear.
pub(super) const RARELY: Duration = Duration::from_secs(1);

/// Tells the thread that sums up what happened.
pub(super) enum Report {
    /// Has everyone's name, because someone is new.
    Names(Vec<String>),
    Server(Option<Place>),
    /// Has what everyone wears since the last capture.
    Outfits(Vec<(PlayerId, String)>),
    Capture(Captures),
    /// Tells that nobody is there any more.
    Gone,
}

/// Follows everyone on a map.
pub(super) struct Film {
    map: String,
    ids: Ids,
    recent: Arc<Mutex<Captures>>,
    motions: Arc<Mutex<Motions>>,
    reports: Sender<Report>,
    /// Counts the names that were reported.
    named: usize,
    /// Is when that was last read which rarely changes.
    asked: Option<Instant>,
    /// Is when people were last seen, or missing once it was reported that they are gone.
    seen: Option<Instant>,
}

impl Film {
    /// Reads earlier recordings of the map, and starts a thread that sums up what happens.
    pub(super) fn start(
        map: &str,
        you: &str,
        tell: impl Fn(News) -> ControlFlow<()> + Send + 'static,
    ) -> Self {
        let mut ids = Ids::default();
        // The first name always gets an id.
        let _ = ids.player(you);
        let older = read_older(map, &mut ids);
        let recent = Arc::new(Mutex::new(Captures::default()));
        let motions = Arc::new(Mutex::new(Motions::default()));
        let shared = (Arc::clone(&recent), Arc::clone(&motions));
        let summary = Summary::new(tell, map.to_owned(), older, shared.0, shared.1);
        let (reports, reported) = mpsc::channel();
        thread::spawn(move || summary.write(&reported));
        Film {
            map: map.to_owned(),
            ids,
            recent,
            motions,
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

    /// Returns whether it follows this map.
    pub(super) fn is_of(&self, map: &str) -> bool {
        self.map == map
    }

    /// Reports once that people are gone, after nobody was seen for a while.
    pub(super) fn miss(&mut self) -> ControlFlow<()> {
        if self.seen.is_some_and(|seen| seen.elapsed() > 2 * GAP) {
            self.seen = None;
            self.report(Report::Gone)?;
        }
        ControlFlow::Continue(())
    }

    /// Adds everyone as they are now.
    pub(super) fn add(&mut self, session: &mut Session, samples: &[Sample]) -> ControlFlow<()> {
        let now = unix_time();
        let mut captures = Captures::default();
        // There are far more ids than people who could ever join.
        let _ = self.ids.capture(now, samples, &mut captures);
        // Nothing may show the capture before its motions are there.
        self.add_motions(now, session, samples);
        let mut recent = self.recent.lock().unwrap_or_else(PoisonError::into_inner);
        recent.append(&captures);
        recent.skip_repeats();
        recent.forget_before(now.before(RECENT));
        drop(recent);
        self.seen = Some(Instant::now());
        if self.ids.names().len() != self.named {
            self.named = self.ids.names().len();
            self.report(Report::Names(self.ids.names().to_vec()))?;
        }
        self.report(Report::Capture(captures))?;
        if self.asked.is_none_or(|asked| asked.elapsed() >= RARELY) {
            self.asked = Some(Instant::now());
            let ids = self.ids.players(samples).unwrap_or_default();
            // Everything else works without the server.
            let server = session.server(samples).ok().flatten();
            let server = server.map(|server| place(&server, &ids));
            self.report(Report::Server(server))?;
            let outfits = session.outfits(samples).into_iter();
            let outfits = outfits.filter_map(|(player, outfit)| Some((*ids.get(player)?, outfit)));
            self.report(Report::Outfits(outfits.collect()))?;
        }
        ControlFlow::Continue(())
    }

    /// Adds what the animations of the people in the samples follow, and what they have for fishing.
    fn add_motions(&mut self, now: UnixTime, session: &mut Session, samples: &[Sample]) {
        let ((found, things), gear) = (session.motions(samples), session.gear(samples));
        let ids = self.ids.players(samples).unwrap_or_default();
        let mut own: Vec<Vec<Motion>> = vec![Vec::new(); ids.len()];
        for (player, motion) in found {
            if let Some(own) = own.get_mut(player) {
                own.push(motion);
            }
        }
        let mut motions = self.motions.lock().unwrap_or_else(PoisonError::into_inner);
        for (player, gear) in gear {
            if let Some(player) = ids.get(player) {
                motions.gear.add(*player, now, gear);
            }
        }
        for (player, own) in ids.into_iter().zip(own) {
            motions.add(player, now, own);
        }
        for thing in things {
            let name = thing.name.into();
            let (place, turn) = (lycan_recording::place(thing.position), upright(thing.turn));
            motions.things.add(&name, now, place, turn);
            motions.add(Who::Thing(name), now, thing.motions);
        }
    }
}

/// Returns what the server knows, where the players in the samples have these ids.
fn place(server: &Server, ids: &[PlayerId]) -> Place {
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
