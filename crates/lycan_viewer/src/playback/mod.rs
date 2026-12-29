//! Moves through a recording, and tells where everyone is.

mod everyone;
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "the next change moves characters with it")
)]
pub(crate) mod guess;
#[cfg(test)]
mod samples;
mod trails;

use std::time::Duration;

use bevy::prelude::*;

pub(crate) use self::everyone::{Someone, everyone};
pub(crate) use self::trails::{FRESH, trails};
use crate::recording::Opened;
use crate::settings::Settings;

/// Is the moment of the recording that is shown.
#[derive(Debug, Default, Resource)]
pub(crate) struct Playback {
    /// Is the time since the first capture, also between two milliseconds so that people move smoothly.
    pub(crate) moment: Duration,
    pub(crate) is_playing: bool,
    /// Is set while the view keeps up with the running game.
    pub(crate) is_live: bool,
    /// Is set while the mouse holds the moment, which must not run away then.
    pub(crate) is_held: bool,
    /// Is the moment before the last jump, to go back to.
    before: Option<Duration>,
}

impl Playback {
    /// Starts at the first moment, or keeps up with the running game.
    pub(crate) fn start(opened: &Opened) -> Self {
        let mut playback = Playback::default();
        if opened.live.is_some() {
            playback.keep_up(opened);
        }
        playback
    }

    /// Shows what happens in the running game now, and from now on.
    pub(crate) fn keep_up(&mut self, opened: &Opened) {
        self.moment = opened.edge();
        (self.is_playing, self.is_live) = (true, true);
    }

    /// Stops at this moment.
    pub(crate) fn pause(&mut self) {
        (self.is_playing, self.is_live) = (false, false);
    }

    /// Goes to a moment.
    pub(crate) fn go_to(&mut self, moment: Duration) {
        self.moment = moment;
        self.is_live = false;
    }

    /// Goes to a moment far away, and remembers this one.
    pub(crate) fn jump(&mut self, moment: Duration) {
        self.before = Some(self.moment);
        self.go_to(moment);
    }

    /// Goes back to before the last jump, or forward again after that.
    pub(crate) fn go_back(&mut self) {
        if let Some(before) = self.before {
            self.jump(before);
        }
    }

    /// Plays or stops, and starts over when it was at the end.
    pub(crate) fn toggle(&mut self, opened: &Opened) {
        if self.is_playing {
            self.pause();
            return;
        }
        self.is_playing = true;
        if opened.live.is_none() && self.moment >= opened.end.since_begin() {
            self.moment = Duration::ZERO;
        }
    }
}

/// Goes on with the recording while it plays.
pub(crate) fn play(
    mut playback: ResMut<Playback>,
    opened: Option<Res<Opened>>,
    settings: Res<Settings>,
    time: Res<Time<Real>>,
) {
    let Some(opened) = opened.filter(|_| playback.is_playing && !playback.is_held) else {
        return;
    };
    if playback.is_live {
        playback.moment = opened.edge();
        return;
    }
    let end = match opened.live {
        // The timeline ends a bit before the edge, and whoever goes to its end wants to keep up.
        Some(_) => opened.edge().min(opened.end.since_begin()),
        None => opened.end.since_begin(),
    };
    playback.moment += time.delta().mul_f64(settings.speed.into());
    if settings.grows {
        // There would be no voxels before the start of their range.
        playback.moment = playback.moment.max(settings.time.start.since_begin());
    }
    if playback.moment >= end {
        playback.moment = end;
        // Playing goes on for as long as the game does.
        playback.is_live = opened.live.is_some();
        playback.is_playing = playback.is_live;
    }
}

#[cfg(test)]
mod tests {

    use super::samples::{at, open};
    use super::*;
    use crate::recording::live::samples::live;

    #[test]
    fn going_back_undoes_a_jump_and_the_next_time_repeats_it() {
        let mut playback = Playback::default();
        playback.go_back();
        assert_eq!(playback.moment, Duration::ZERO);
        playback.jump(at(5000.0));
        playback.moment = at(6000.0);
        playback.go_back();
        assert_eq!(playback.moment, Duration::ZERO);
        playback.go_back();
        assert_eq!(playback.moment, at(6000.0));
    }

    #[test]
    fn the_running_game_goes_on_until_the_user_looks_at_another_moment() {
        let mut opened = open();
        assert!(!Playback::start(&opened).is_live);
        opened.live = Some(live(&[]));
        let mut playback = Playback::start(&opened);
        assert!(playback.is_live && playback.is_playing);
        assert_eq!(playback.moment, opened.end.since_begin());
        playback.jump(at(1000.0));
        assert!(!playback.is_live && playback.is_playing);
        playback.keep_up(&opened);
        playback.toggle(&opened);
        assert!(!playback.is_live && !playback.is_playing);
    }
}
