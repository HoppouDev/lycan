//! Writes names and times for people.

use std::time::Duration;

use jiff::Timestamp;
use jiff::tz::TimeZone;
use lycan_recording::UnixTime;
use unicode_width::UnicodeWidthStr;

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

/// Formats a time as minutes and seconds, with hours when there are any.
pub(crate) fn clock(time: Duration) -> String {
    let seconds = time.as_secs();
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    match hours {
        0 => format!("{minutes}:{seconds:02}"),
        _ => format!("{hours}:{minutes:02}:{seconds:02}"),
    }
}

/// Writes a date and time where this computer is.
pub(crate) fn date(time: UnixTime, format: &str) -> String {
    let time = Timestamp::from_millisecond(time.as_millis() as i64).unwrap_or_default();
    time.to_zoned_datetime(TimeZone::system())
        .strftime(format)
        .to_string()
}

/// Tells that someone came.
pub(crate) fn joined(name: &str) -> String {
    format!("{name} joined")
}

/// Tells that someone went.
pub(crate) fn left(name: &str) -> String {
    format!("{name} left")
}

/// Returns a name, or a note when it only has characters that nobody can see.
pub(crate) fn readable(name: &str) -> &str {
    match name.split_whitespace().all(|word| word.width() == 0) {
        true => "(no visible name)",
        false => name.trim(),
    }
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

    #[test]
    fn times_only_have_hours_when_there_are_any() {
        let clocks = [59, 61, 3661].map(|seconds| clock(Duration::from_secs(seconds)));
        assert_eq!(clocks, ["0:59", "1:01", "1:01:01"]);
    }

    #[test]
    fn only_names_without_anything_to_see_get_a_note() {
        for name in ["", "  ", "\u{200b}", "\u{e0021}\u{e0021} \u{e0021}"] {
            assert_eq!(readable(name), "(no visible name)", "{name:?}");
        }
        for name in ["Anna", "\u{1f338}", "\u{82b1}"] {
            assert_eq!(readable(name), name);
        }
        assert_eq!(readable(" Anna "), "Anna");
    }
}
