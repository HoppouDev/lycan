//! Follows the players of a running game, through rejoining and map changes, until it closes.

use std::thread::sleep;
use std::time::{Duration, Instant};

use lycan_recording::gear::Gear;
use lycan_recording::motion::Motion;
use mat::{Memory, Process};

use crate::error::Result;
pub use crate::facts::Thing;
use crate::facts::{self, Facts, Look, Watch};
use crate::game::GAME;
use crate::hooks;
use crate::objects::Objects;
use crate::players::{self, Index, Sample};
use crate::server::{self, Server};

/// Is the time between two looks at the players.
///
/// It follows running players closely, while 8 hours with 60 players stay below 900 MB.
pub const INTERVAL: Duration = Duration::from_millis(50);
/// Is the time between two looks at what others call.
///
/// Fast players hit notes 45 ms apart, and the game only keeps the last one.
pub(crate) const LISTEN_INTERVAL: Duration = Duration::from_millis(10);
/// Is the time between two looks at the signals to animations, which rarely last longer.
const GLANCE_INTERVAL: Duration = Duration::from_millis(1);
/// Is how long to wait before searching again, because a search is slow and a menu can stay open for hours.
pub const SEARCH_INTERVAL: Duration = Duration::from_millis(500);

/// Is how often the layout is checked before it counts as wrong.
///
/// The garbage collector can move a player in the middle of a check.
const CHECKS: u32 = 10;

/// Tells what a game is doing.
#[derive(Debug)]
pub enum State {
    /// Means that the game is gone, and a new session is needed when it returns.
    Closed,
    /// Means that nobody is found, such as in a menu.
    Searching,
    /// Has the players, the local one first and never none.
    Playing(Vec<Sample>),
}

/// Holds a running game and what is known about it.
#[derive(Debug)]
pub struct Session {
    sbox: Process,
    objects: Objects,
    /// Belongs to the players that were read last.
    index: Index,
    watch: Watch,
    checks_left: u32,
    /// Tells whether loading the hooks was tried, which needs no second time.
    was_loaded: bool,
}

impl Session {
    /// Finds the running game.
    ///
    /// # Errors
    ///
    /// Fails when the game does not run or can't be read.
    pub fn find() -> mat::Result<Self> {
        Ok(Session {
            sbox: Process::find(GAME)?,
            // Nobody is found with an empty map, and that gets a real one.
            objects: Objects::default(),
            index: Index::default(),
            watch: Watch::default(),
            checks_left: CHECKS,
            was_loaded: false,
        })
    }

    /// Reads the players as they are now.
    ///
    /// # Errors
    ///
    /// Fails when the game can't be read or an update changed its layout.
    pub fn players(&mut self) -> Result<State> {
        if !self.sbox.is_running() {
            return Ok(State::Closed);
        }
        let (mut samples, index) = match players::read(&self.sbox, &self.objects) {
            Err(e @ mat::Error::Denied { .. }) => return Err(e.into()),
            Err(e) if e.is_fatal() => return Ok(State::Closed),
            found => found.unwrap_or_default(),
        };
        self.index = index;
        if samples.is_empty() {
            self.watch.pause();
            // Rejoining leaves old copies of a game loaded, and each new map picks one at random.
            if let Ok(map) = self.sbox.map() {
                self.objects = Objects::new(map);
            }
            return Ok(State::Searching);
        }
        if self.checks_left > 0 {
            self.checks_left -= 1;
            return match players::check_layout(&self.sbox, &self.objects.map) {
                Ok(()) => {
                    self.checks_left = 0;
                    // The check took a while, so the first samples are old.
                    self.players()
                }
                Err(e) if self.checks_left == 0 => Err(e),
                Err(_) => Ok(State::Searching),
            };
        }
        samples.sort_by_key(|sample| !sample.is_local);
        Ok(State::Playing(samples))
    }

    /// Looks for the hooks while nobody is found, loads them if they are missing, and returns what there is to say.
    ///
    /// This changes the running game, and without them short events can get lost.
    pub fn hook(&mut self) -> Option<String> {
        if self.watch.has_hooks() {
            return None;
        }
        let mut news = None;
        let mut ring = hooks::ring(&self.sbox, &self.objects.map);
        if ring.is_none() && !self.was_loaded && hooks::can_load(&self.sbox, &self.objects.map) {
            self.was_loaded = true;
            news = Some(hooks::load(&self.sbox));
            // Only a new map has the library.
            if let Ok(map) = self.sbox.map() {
                self.objects = Objects::new(map);
                ring = hooks::ring(&self.sbox, &self.objects.map);
            }
        }
        if let Some(ring) = ring {
            self.watch.use_hooks(ring);
        }
        news
    }

    /// Reads the server that the players are on, or nothing when nobody else can join.
    ///
    /// # Errors
    ///
    /// Fails when the game can't be read or an update changed its layout.
    pub fn server(&self, samples: &[Sample]) -> Result<Option<Server>> {
        server::read(&self.sbox, &self.objects.map, samples)
    }

    /// Returns the number of the game's process.
    pub fn game(&self) -> u32 {
        self.sbox.pid().as_raw().cast_unsigned()
    }

    /// Reads what the players that were read last wear, each with their place in the samples.
    ///
    /// The texts are those of [`Channel::Outfit`](lycan_recording::change::Channel::Outfit).
    /// Whoever can't be read right now is missing.
    pub fn outfits(&self, samples: &[Sample]) -> Vec<(usize, String)> {
        facts::outfits(&Look {
            sbox: &self.sbox,
            objects: &self.objects,
            index: &self.index,
            samples,
        })
    }

    /// Reads what the animations of the players that were read last follow, each with their place in the samples, and all things.
    ///
    /// Without hooks, signals are only noticed during [`Session::wait`], and whoever can't be read right now is missing.
    pub fn motions(&mut self, samples: &[Sample]) -> (Vec<(usize, Motion)>, Vec<Thing>) {
        let (watch, look) = self.look(samples);
        watch.motions(&look)
    }

    /// Reads what the players that were read last have for fishing, each with their place in the samples.
    ///
    /// Whatever rarely changes is only in some of the results.
    pub fn gear(&mut self, samples: &[Sample]) -> Vec<(usize, Gear)> {
        let (watch, look) = self.look(samples);
        watch.gear(&look)
    }

    /// Waits for some time, and without hooks notices the signals to animations meanwhile.
    pub fn wait(&mut self, samples: &[Sample], time: Duration) {
        if self.watch.is_hooked() {
            sleep(time);
            return;
        }
        let end = Instant::now() + time;
        while let Some(left) = end.checked_duration_since(Instant::now()) {
            sleep(left.min(GLANCE_INTERVAL));
            let (watch, look) = self.look(samples);
            watch.listen_to_motions(&look);
        }
    }

    /// Reads what else there is to know about the players that were read last, and about the world.
    pub(crate) fn facts(&mut self, samples: &[Sample]) -> Facts {
        let (watch, look) = self.look(samples);
        watch.read(&look)
    }

    /// Notices what others call for the next facts, unless hooks do so.
    pub(crate) fn listen(&mut self, samples: &[Sample]) {
        let (watch, look) = self.look(samples);
        watch.listen(&look);
    }

    /// Returns what facts are read with, and what they are read from.
    pub(crate) fn look<'a>(&'a mut self, samples: &'a [Sample]) -> (&'a mut Watch, Look<'a>) {
        let look = Look {
            sbox: &self.sbox,
            objects: &self.objects,
            index: &self.index,
            samples,
        };
        (&mut self.watch, look)
    }
}
