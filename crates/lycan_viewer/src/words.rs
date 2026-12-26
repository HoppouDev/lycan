//! Writes names, times, distances and what people do.

use std::time::Duration;

use unicode_width::UnicodeWidthStr;

/// Is the length of a game unit in meters, because the game measures in inches.
pub(crate) const METERS: f32 = 0.0254;
/// Is slower than anyone walks in meters per second, but above what swaying and rounding cause.
pub(crate) const MOVING: f32 = 0.2;
/// Is from how many people on they are only counted, such as after the server restarted.
pub(crate) const CROWD: usize = 6;

/// Are the lengths that the scale of a map can have in meters.
pub(crate) const SCALES: [f32; 7] = [200.0, 100.0, 50.0, 20.0, 10.0, 5.0, 2.0];

/// Holds where someone is as seen from the local player.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Away {
    /// Is how far away they are.
    pub(crate) meters: f32,
    /// Is an angle in degrees, with 0 to the right and 90 up.
    pub(crate) direction: f32,
}

/// Tells whether someone moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Activity {
    /// Is in meters per second.
    Moving(f32),
    /// Is for someone who stands or sits.
    Still {
        /// Is how long they have been there.
        time: Duration,
        /// Is set when they already stood there when they were first seen.
        at_least: bool,
    },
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

/// Tells that someone came.
pub(crate) fn joined(name: &str) -> String {
    format!("{name} joined")
}

/// Tells that someone went, and how long they were there if that is known.
pub(crate) fn left(name: &str, after: Option<Duration>) -> String {
    match after {
        Some(time) => format!("{name} left after {}", clock(time)),
        None => format!("{name} left"),
    }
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
