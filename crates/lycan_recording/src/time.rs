//! Tells when something happened, on the clock or in a recording.

use std::ops::Add;
use std::time::Duration;

/// Is a time on the clock, in whole milliseconds since 1970.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct UnixTime(u64);

impl UnixTime {
    /// Is later than anything.
    pub const MAX: Self = UnixTime(u64::MAX);

    /// Returns the time this many milliseconds after 1970 started.
    #[inline]
    pub const fn from_millis(millis: u64) -> Self {
        UnixTime(millis)
    }

    /// Returns the milliseconds since 1970.
    #[inline]
    pub const fn as_millis(self) -> u64 {
        self.0
    }

    /// Returns the time since 1970.
    pub const fn since_epoch(self) -> Duration {
        Duration::from_millis(self.0)
    }

    /// Returns how much later this is than another time, which is nothing when it is earlier.
    #[inline]
    pub const fn since(self, earlier: Self) -> Duration {
        Duration::from_millis(self.0.saturating_sub(earlier.0))
    }

    /// Returns the moment that this is in a recording that began at `begin`.
    #[inline]
    pub fn moment(self, begin: Self) -> Moment {
        Moment::from(self.since(begin))
    }

    /// Returns the time that is this much earlier.
    #[must_use]
    pub fn before(self, span: Duration) -> Self {
        UnixTime(self.0.saturating_sub(millis(span)))
    }
}

impl From<Duration> for UnixTime {
    /// Returns the time this long after 1970 started, without parts of a millisecond.
    #[inline]
    fn from(since_epoch: Duration) -> Self {
        UnixTime(millis(since_epoch))
    }
}

impl Add<Duration> for UnixTime {
    type Output = Self;

    #[inline]
    fn add(self, span: Duration) -> Self {
        UnixTime(self.0.saturating_add(millis(span)))
    }
}

/// Is a moment of a recording, in whole milliseconds since its first capture.
///
/// This reaches 49 days, and everything after that counts as [`Moment::MAX`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Moment(u32);

impl Moment {
    /// Is the first capture.
    pub const BEGIN: Self = Moment(0);
    /// Is after every other moment.
    pub const MAX: Self = Moment(u32::MAX);

    /// Returns the moment this many milliseconds after the first capture.
    #[inline]
    pub const fn from_millis(millis: u32) -> Self {
        Moment(millis)
    }

    /// Returns the milliseconds since the first capture.
    #[inline]
    pub const fn as_millis(self) -> u32 {
        self.0
    }

    /// Returns the time since the first capture.
    #[inline]
    pub fn since_begin(self) -> Duration {
        Duration::from_millis(self.0.into())
    }

    /// Returns how much later this is than another moment, which is nothing when it is earlier.
    #[inline]
    pub fn since(self, earlier: Self) -> Duration {
        Duration::from_millis(self.0.saturating_sub(earlier.0).into())
    }

    /// Returns the moment that is this much earlier, or the first one.
    #[must_use]
    pub fn before(self, span: Duration) -> Self {
        Moment(self.0.saturating_sub(Moment::from(span).0))
    }
}

impl From<Duration> for Moment {
    /// Returns the moment this long after the first capture, without parts of a millisecond.
    #[inline]
    fn from(since_begin: Duration) -> Self {
        Moment(millis(since_begin).try_into().unwrap_or(u32::MAX))
    }
}

impl Add<Duration> for Moment {
    type Output = Self;

    #[inline]
    fn add(self, span: Duration) -> Self {
        Moment(self.0.saturating_add(Moment::from(span).0))
    }
}

/// Returns the whole milliseconds of a time span.
#[inline]
fn millis(span: Duration) -> u64 {
    // The method of `Duration` calculates with 128 bits, which is slow for millions of pieces.
    (span.as_secs().saturating_mul(1000)).saturating_add(span.subsec_millis().into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_moment_and_its_beginning_give_the_time_again() {
        let begin = UnixTime::from_millis(1_798_233_756_123);
        let time = begin + Duration::from_micros(2500);
        assert_eq!(time.moment(begin), Moment::from_millis(2));
        assert_eq!(begin + time.moment(begin).since_begin(), time);
        assert_eq!(time.before(Duration::from_millis(2)), begin);
    }

    #[test]
    fn times_stop_at_their_ends() {
        let (early, late) = (Moment::from_millis(5), Moment::from_millis(9));
        assert_eq!(early.since(late), Duration::ZERO);
        assert_eq!(early.before(Duration::from_secs(1)), Moment::BEGIN);
        assert_eq!(Moment::MAX + Duration::from_secs(1), Moment::MAX);
        assert_eq!(Moment::from(Duration::MAX), Moment::MAX);
        assert_eq!(UnixTime::default().since(UnixTime::MAX), Duration::ZERO);
        assert_eq!(UnixTime::MAX + Duration::MAX, UnixTime::MAX);
    }
}
