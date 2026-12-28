//! Writes times for people.

use std::time::Duration;

use jiff::Timestamp;
use jiff::tz::TimeZone;
use lycan_recording::UnixTime;

/// Is the format of a time that doesn't need seconds.
pub(crate) const SHORT: &str = "%H:%M";
/// Is the format of a time with seconds.
pub(crate) const EXACT: &str = "%H:%M:%S";

/// Is up to how many minutes seconds still matter.
const FEW_MINUTES: u64 = 10;

/// Writes about how long something is, such as `0.4 s` or `5 min`.
pub(crate) fn about(seconds: f32) -> String {
    let (number, unit) = match seconds {
        ..60.0 => (seconds, "s"),
        ..3600.0 => (seconds / 60.0, "min"),
        _ => (seconds / 3600.0, "h"),
    };
    match number {
        ..0.095 => format!("{number:.2} {unit}"),
        ..9.5 => format!("{number:.1} {unit}").replace(".0 ", " "),
        _ => format!("{number:.0} {unit}"),
    }
}

/// Writes how long something is, such as `10 h 49 min`.
pub(crate) fn long(time: Duration) -> String {
    let seconds = time.as_secs();
    match (seconds / 3600, seconds / 60 % 60, seconds % 60) {
        (0, 0, seconds) => format!("{seconds} s"),
        (0, minutes @ ..FEW_MINUTES, seconds @ 1..) => format!("{minutes} min {seconds} s"),
        (0, minutes, _) => format!("{minutes} min"),
        (hours, 0, _) => format!("{hours} h"),
        (hours, minutes, _) => format!("{hours} h {minutes} min"),
    }
}

/// Writes a date and time where this computer is.
pub(crate) fn date(time: UnixTime, format: &str) -> String {
    let time = Timestamp::from_millisecond(time.as_millis() as i64).unwrap_or_default();
    time.to_zoned_datetime(TimeZone::system())
        .strftime(format)
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn about_uses_the_largest_unit_with_few_digits() {
        let times = [0.02, 0.38, 1.0, 12.3, 90.0, 3600.0, 36_000.0].map(about);
        assert_eq!(
            times,
            ["0.02 s", "0.4 s", "1 s", "12 s", "1.5 min", "1 h", "10 h"]
        );
    }

    #[test]
    fn a_long_time_has_two_units_at_most() {
        let times =
            [5, 60, 99, 754, 3600, 38_947].map(|seconds| long(Duration::from_secs(seconds)));
        assert_eq!(
            times,
            ["5 s", "1 min", "1 min 39 s", "12 min", "1 h", "10 h 49 min"]
        );
    }
}
