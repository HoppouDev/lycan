//! Sums up what happened in the running game, again and again.

use std::ops::ControlFlow;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use lycan::clock::unix_time;
use lycan_recording::steps::beat;
use lycan_recording::{Captures, MapId, Recording, UnixTime};

use super::News;
use super::film::Report;
use crate::recording::{Live, Motions, Opened, Outfits, Place};

/// Is the least time between two summaries, because each goes through everything that happened.
const REFRESH: Duration = Duration::from_millis(500);
/// Is how many times longer that is than a summary takes, which leaves the processor to the game.
const REST: u32 = 10;

/// Is dropped once the view took a summary, or does not want any more.
#[derive(Debug)]
pub(crate) struct Ticket(#[expect(dead_code, reason = "only its existence counts")] Arc<()>);

/// Sums up what happened on a map since the viewer looks at it.
pub(super) struct Summary<T> {
    tell: T,
    map: String,
    captures: Captures,
    names: Vec<String>,
    older: Arc<Captures>,
    recent: Arc<Mutex<Captures>>,
    motions: Arc<Mutex<Motions>>,
    server: Option<Place>,
    outfits: Outfits,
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
    /// Starts without anything that happened.
    ///
    /// `recent` always has the last captures, and `motions` what animations follow.
    pub(super) fn new(
        tell: T,
        map: String,
        older: Captures,
        recent: Arc<Mutex<Captures>>,
        motions: Arc<Mutex<Motions>>,
    ) -> Self {
        Summary {
            tell,
            map,
            captures: Captures::default(),
            names: Vec::new(),
            older: Arc::new(older),
            recent,
            motions,
            server: None,
            outfits: Outfits::default(),
            time: UnixTime::default(),
            is_open: false,
            is_stale: false,
            unread: Weak::new(),
        }
    }

    /// Sums up all reports until none can come any more or nobody listens.
    pub(super) fn write(mut self, reports: &Receiver<Report>) {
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
            Report::Outfits(outfits) => {
                for (player, outfit) in outfits {
                    self.outfits.add(player, self.time, &outfit);
                }
            }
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
            motions: Arc::clone(&self.motions),
            older: Arc::clone(&self.older),
            server: self.server.clone(),
        };
        let maps = vec![self.map.clone()];
        let recording = Recording::new(self.captures.clone(), self.names.clone(), maps);
        // A new map starts a new film, so there is only one.
        let outfits = self.outfits.clone();
        let opened = Opened::follow(Arc::new(recording), MapId::default(), live, outfits);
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

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use bevy::math::Vec3;
    use lycan_recording::PlayerId;
    use lycan_recording::samples::captures;

    use super::*;

    #[test]
    fn a_summary_knows_who_wore_what_when() {
        let (sender, news) = mpsc::channel();
        let tell = move |new| match sender.send(new) {
            Ok(()) => ControlFlow::Continue(()),
            Err(_) => ControlFlow::Break(()),
        };
        let map = "pond".to_owned();
        let older = Captures::default();
        let mut summary = Summary::new(tell, map, older, Arc::default(), Arc::default());
        for (time, outfit) in [(1000, "top=sleeve"), (3000, "top=dress")] {
            let capture = captures(&[(time, 0, &[(0, Vec3::ZERO)])]);
            summary.add(Report::Capture(capture));
            let outfits = vec![(PlayerId::YOU, outfit.to_owned())];
            summary.add(Report::Outfits(outfits));
        }
        assert!(summary.show().is_continue());
        let Ok(News::Opened(opened)) = news.recv() else {
            panic!("the first summary should open the game");
        };
        for (moment, outfit) in [(0, "top=sleeve"), (1999, "top=sleeve"), (2000, "top=dress")] {
            let worn = opened.outfit(PlayerId::YOU, Duration::from_millis(moment));
            assert_eq!(*worn, *outfit, "at {moment}");
        }
    }
}
