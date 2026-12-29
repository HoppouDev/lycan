//! Has what only the running game knows.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use bevy::platform::collections::HashMap;
use lycan_recording::{Captures, PlayerId, UnixTime};

use super::motions::Motions;

/// Is how far the view stays behind the game.
///
/// It has to be longer than [`INTERVAL`](lycan::session::INTERVAL), between which people move in a line, so that people move smoothly.
pub(crate) const DELAY: Duration = Duration::from_millis(100);

/// Is what only the running game knows.
#[derive(Clone, Debug)]
pub(crate) struct Live {
    /// Is up to when this knows what happened.
    pub(crate) time: UnixTime,
    /// Has the last captures, also those that came after this was summed up.
    pub(crate) recent: Arc<Mutex<Captures>>,
    /// Has what animations follow, up to the last capture.
    pub(crate) motions: Arc<Mutex<Motions>>,
    /// Has the captures of earlier recordings of the map, for its voxels.
    pub(crate) older: Arc<Captures>,
    /// Is missing when nobody else can join.
    pub(crate) server: Option<Place>,
}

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

#[cfg(test)]
pub(crate) mod samples {
    use lycan_recording::samples::{Sample, captures};

    use super::*;

    /// Returns a running game with these recent captures.
    pub(crate) fn live(recent: &[Sample<'_>]) -> Live {
        Live {
            time: UnixTime::default(),
            recent: Arc::new(Mutex::new(captures(recent))),
            motions: Arc::default(),
            older: Arc::default(),
            server: None,
        }
    }
}
