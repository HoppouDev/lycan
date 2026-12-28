//! Tells the time in a way that never goes back.

use std::sync::{Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use lycan_recording::UnixTime;

/// Is shared by everything that dates captures, so that all of them fit together.
static CLOCK: Mutex<Clock> = Mutex::new(Clock {
    last: Duration::ZERO,
    shift: Duration::ZERO,
});

/// Makes up for a clock that was set back.
#[derive(Debug)]
struct Clock {
    /// Is what the clock of the computer said last.
    last: Duration,
    /// Is by how much it was set back so far.
    shift: Duration,
}

impl Clock {
    /// Returns the time for what the clock of the computer says now.
    fn tell(&mut self, now: Duration) -> Duration {
        self.shift += self.last.saturating_sub(now);
        self.last = now;
        now + self.shift
    }
}

/// Returns the time now, which goes on also when the clock is set back.
///
/// Captures have to be in the order of time, or a recording can't be played.
pub fn unix_time() -> UnixTime {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    // Nothing can be left half done.
    let mut clock = CLOCK.lock().unwrap_or_else(PoisonError::into_inner);
    clock.tell(now.unwrap_or_default()).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_goes_on_after_the_clock_was_set_back() {
        let mut clock = Clock {
            last: Duration::ZERO,
            shift: Duration::ZERO,
        };
        let seconds = [100, 101, 71, 72, 200, 199].map(Duration::from_secs);
        let told = seconds.map(|now| clock.tell(now).as_secs());
        assert_eq!(told, [100, 101, 101, 102, 230, 230]);
    }
}
