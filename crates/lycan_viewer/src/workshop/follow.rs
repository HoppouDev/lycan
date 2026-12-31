//! Follows the running game, as a recording in memory that grows.

use std::ops::ControlFlow;
use std::thread::sleep;
use std::time::{Duration, Instant};

use lycan::players::Sample;
use lycan::session::{INTERVAL, SEARCH_INTERVAL, Session, State};

use super::News;
use super::film::{Film, RARELY};
use crate::objects::remote::Game;

/// Is how long to wait after an error, which rarely goes away at once.
const RETRY: Duration = Duration::from_secs(5);

/// Follows the game until `tell` returns that nobody listens any more.
pub(crate) fn follow(tell: impl Fn(News) -> ControlFlow<()> + Clone + Send + 'static) {
    let mut follower = Follower {
        tell,
        film: None,
        said: String::new(),
        game: None,
        asked: None,
    };
    while follower.watch().is_continue() {
        sleep(SEARCH_INTERVAL);
    }
}

struct Follower<T> {
    tell: T,
    film: Option<Film>,
    /// Is what was said last, which spares saying it again.
    said: String,
    /// Is the game that was told last, and when it was looked at.
    game: Option<Game>,
    asked: Option<Instant>,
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
                Ok(State::Playing(samples)) if self.can_add(&samples) => {
                    self.add(&mut session, &samples)?;
                    session.wait(&samples, INTERVAL);
                }
                Ok(State::Closed) => return ControlFlow::Continue(()),
                Ok(State::Playing(_) | State::Searching) => {
                    let text = "Looking for you in the sandbox gamemode or Mouse Fishing";
                    self.wait(text.to_owned())?;
                    if let Some(news) = session.hook() {
                        eprintln!("{news}");
                    }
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
        let is_same = |film: &Film| film.is_of(&samples[0].scene);
        samples[0].is_local || self.film.as_ref().is_some_and(is_same)
    }

    /// Tells what the game has to do first, and that people are gone.
    fn wait(&mut self, text: String) -> ControlFlow<()> {
        if let Some(film) = &mut self.film {
            film.miss()?;
        }
        self.meet(None)?;
        self.say(text)
    }

    /// Tells which game is running, unless that is known already.
    fn meet(&mut self, game: Option<Game>) -> ControlFlow<()> {
        if self.game != game {
            (self.tell)(News::Game(game.clone()))?;
            self.game = game;
        }
        ControlFlow::Continue(())
    }

    fn say(&mut self, text: String) -> ControlFlow<()> {
        if self.said != text {
            (self.tell)(News::Waiting(text.clone()))?;
            self.said = text;
        }
        ControlFlow::Continue(())
    }

    /// Adds everyone as they are now.
    fn add(&mut self, session: &mut Session, samples: &[Sample]) -> ControlFlow<()> {
        let map = &samples[0].scene;
        let Some(film) = self.film.as_mut().filter(|film| film.is_of(map)) else {
            self.say(format!("Reading earlier recordings of {map}"))?;
            // The samples are old by the time that this is done.
            self.film = Some(Film::start(map, &samples[0].name, self.tell.clone()));
            return ControlFlow::Continue(());
        };
        self.said.clear();
        film.add(session, samples)?;
        if self.game.is_none() || self.asked.is_none_or(|asked| asked.elapsed() >= RARELY) {
            self.asked = Some(Instant::now());
            self.meet(Some(Game {
                process: session.game(),
                scene: map.clone(),
            }))?;
        }
        ControlFlow::Continue(())
    }
}
