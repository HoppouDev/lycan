//! Shows the time of the recording, with the moment and the range that voxels show.

use std::fmt::Write;

use bevy::prelude::*;
use jiff::Timestamp;
use jiff::tz::TimeZone;
use lycan_window::{Show, Span, Tick};
use slint::{ComponentHandle, SharedString};

use super::{Front, model};
use crate::people::Chosen;
use crate::playback::Playback;
use crate::recording::{GRAPH, Opened};
use crate::settings::Settings;
use crate::text::{EXACT, SHORT, date};

/// Are the speeds from slow to fast.
pub(crate) const SPEEDS: [f32; 5] = [1.0, 10.0, 60.0, 300.0, 1000.0];
/// Is the shortest range in milliseconds, so that both ends stay apart.
const SHORTEST: u32 = 10_000;
/// Are the times between two labels in seconds.
const STEPS: [i64; 9] = [10, 60, 300, 600, 1800, 3600, 7200, 21_600, 86_400];
/// Is the room for a label with a gap, in pixels.
const LABEL: f32 = 64.0;
/// Is how high the graph is where the fewest people were, so that it is still visible.
const LOWEST: f32 = 0.2;
/// Is the smallest difference that fills the graph, because one person more is no crowd.
const CROWD: f32 = 7.0;

/// Is the moment under the mouse, in milliseconds since the first capture.
#[derive(Debug, Default, Resource)]
pub(crate) struct Hovered(pub(crate) Option<u32>);

/// Is an end of the part that voxels show.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum End {
    Start,
    Stop,
}

/// Shows what never changes.
pub(super) fn prepare(show: &Show<'_>) {
    let speeds = SPEEDS.map(|speed| SharedString::from(format!("{speed:.0}\u{d7}")));
    show.set_speeds(model(speeds));
}

/// Moves an end of the range to a moment, and the other end along if it is in the way.
pub(crate) fn set_end(settings: &mut Settings, end: End, moment: u32, length: u32) {
    let stop = settings.time.end.min(length);
    let (start, stop) = match end {
        End::Start => {
            let start = moment.min(length.saturating_sub(SHORTEST));
            (start, stop.max(start + SHORTEST))
        }
        End::Stop => {
            let stop = moment.max(SHORTEST);
            (settings.time.start.min(stop - SHORTEST), stop)
        }
    };
    // The last capture belongs to the range as well.
    settings.time = start..if stop >= length { u32::MAX } else { stop };
}

/// Shows the moment, and the one under the mouse.
pub(super) fn show_time(
    front: NonSend<Front>,
    opened: Option<Res<Opened>>,
    playback: Res<Playback>,
    settings: Res<Settings>,
    hovered: Res<Hovered>,
) {
    let (Some(window), Some(opened)) = (front.window(), opened) else {
        return;
    };
    let show = window.global::<Show>();
    let length = opened.length.max(1) as f32;
    let at = |moment: u32, format: &str| date(opened.begin + u64::from(moment), format).into();
    let moment = playback.moment as u32;
    show.set_is_playing(playback.is_playing);
    show.set_is_live(playback.is_live);
    show.set_length(opened.length as i32);
    // Each other place would draw the window again, also when it is in the same pixel.
    let width = window.get_timeline_width().max(1.0) * window.window().scale_factor();
    let place = (playback.moment as f32 / length).min(1.0);
    show.set_moment((place * width).round() / width);
    show.set_time(at(moment, EXACT));
    show.set_date(at(moment, "%-d %B"));
    let speed = SPEEDS.iter().position(|speed| *speed == settings.speed);
    show.set_speed(speed.unwrap_or_default() as i32);
    if let Some(moment) = hovered.0 {
        let time: SharedString = at(moment, EXACT);
        let index = opened.recording.find(opened.begin + u64::from(moment));
        let (capture, _) = opened.recording.capture(index);
        show.set_hovered(moment as f32 / length);
        show.set_hover_text(format!("{time}, {} online", capture.players).into());
    }
}

/// Draws how many people were online, and writes the times below.
pub(super) fn draw(front: NonSend<Front>, opened: Option<Res<Opened>>, mut last: Local<f32>) {
    let (Some(window), Some(opened)) = (front.window(), opened) else {
        return;
    };
    let show = window.global::<Show>();
    if opened.is_changed() {
        let (fewest, most) = opened.span();
        show.set_graph(outline(&opened.online, fewest, most).into());
        let (low, high) = (format!("{fewest:.0}"), format!("{most:.0}"));
        // A flat graph is at the bottom, and needs its number only once.
        let busiest = opened.online.iter().position(|online| *online == most);
        let place = (busiest.unwrap_or_default() as f32 + 0.5) / GRAPH as f32;
        let time = opened.begin + (place * opened.length as f32) as u64;
        let text = format!("Most: {high} at {}", date(time, SHORT));
        show.set_peak(Tick {
            place,
            text: if low == high { "".into() } else { text.into() },
        });
        show.set_most(if low == high { "".into() } else { high.into() });
        show.set_fewest(low.into());
    }
    let width = window.get_timeline_width();
    if std::mem::replace(&mut *last, width) != width || opened.is_changed() {
        let ticks = ticks(opened.begin, opened.length, width);
        let ticks = ticks.into_iter().map(|(place, text)| Tick {
            place,
            text: text.into(),
        });
        show.set_ticks(model(ticks));
    }
}

/// Returns the shape of the graph in a box of 1 by 1, with y down.
fn outline(online: &[f32], fewest: f32, most: f32) -> String {
    let range = (most - fewest).max(CROWD);
    let last = online.len().saturating_sub(1).max(1) as f32;
    let mut path = "M 0 1".to_owned();
    for (index, online) in online.iter().enumerate() {
        let share = (online - fewest).max(0.0) / range;
        let height = LOWEST + share * (1.0 - LOWEST);
        // A `String` takes everything that is written to it.
        let _ = write!(path, " L {:.4} {:.4}", index as f32 / last, 1.0 - height);
    }
    path + " L 1 1 Z"
}

/// Shows the part of the time that voxels show.
pub(super) fn show_range(
    front: NonSend<Front>,
    opened: Option<Res<Opened>>,
    playback: Res<Playback>,
    settings: Res<Settings>,
) {
    let (Some(window), Some(opened)) = (front.window(), opened) else {
        return;
    };
    let show = window.global::<Show>();
    let length = opened.length.max(1) as f32;
    let range = settings.range(playback.moment);
    let end = range.end.min(opened.length);
    show.set_range(Span {
        from: range.start as f32 / length,
        to: end as f32 / length,
    });
    show.set_is_growing(settings.grows);
    let at = |time: u32| date(opened.begin + u64::from(time), SHORT);
    show.set_range_text(match (settings.time.start, settings.time.end) {
        (0, u32::MAX) => "Voxels: all time".into(),
        (start, end) => format!("{}\u{2013}{}", at(start), at(end.min(opened.length))).into(),
    });
}

/// Shows when the picked person was here.
pub(super) fn show_visits(front: NonSend<Front>, opened: Option<Res<Opened>>, chosen: Res<Chosen>) {
    let (Some(window), Some(opened)) = (front.window(), opened) else {
        return;
    };
    if !opened.is_changed() && !chosen.is_changed() {
        return;
    }
    let length = opened.length.max(1) as f32;
    let visits = chosen.last().map(|player| opened.diary.visits(player));
    let visits = visits.unwrap_or_default().iter().map(|visit| Span {
        from: *visit.time.start() as f32 / length,
        to: *visit.time.end() as f32 / length,
    });
    window.global::<Show>().set_visits(model(visits));
}

/// Returns both ends and round times between them with their place from 0 to 1, as many as fit.
fn ticks(begin: u64, length: u32, width: f32) -> Vec<(f32, String)> {
    let mut ticks = vec![(0.0, date(begin, SHORT))];
    if width >= 2.0 * LABEL {
        ticks.push((1.0, date(begin + u64::from(length), SHORT)));
    }
    let room = LABEL / width.max(1.0);
    let has_room = |(place, _): &(f32, String)| (room..=1.0 - room).contains(place);
    let round = round_times(begin, length, (width / LABEL) as usize);
    ticks.extend(round.into_iter().filter(has_room));
    ticks
}

/// Returns round times with their place from 0 to 1, at most `most` of them.
fn round_times(begin: u64, length: u32, most: usize) -> Vec<(f32, String)> {
    let seconds = i64::from(length) / 1000;
    let step = STEPS.into_iter().find(|step| seconds / step <= most as i64);
    let (Some(step), true) = (step, length > 0) else {
        return Vec::new();
    };
    let begin = begin as i64;
    let zone = TimeZone::system();
    // Times are round where this computer is.
    let start = Timestamp::from_millisecond(begin).unwrap_or_default();
    let offset = i64::from(zone.to_offset(start).seconds());
    let first = (begin / 1000 + offset).div_euclid(step) + 1;
    let times = (first..).map(|index| (index * step - offset) * 1000);
    let times = times.take_while(|time| *time < begin + i64::from(length));
    let format = if step < 60 { EXACT } else { SHORT };
    times
        .map(|time| {
            let share = (time - begin) as f32 / length as f32;
            (share, date(time as u64, format))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_end_pushes_the_other_one_along() {
        let mut settings = Settings::default();
        let length = 3_600_000;
        set_end(&mut settings, End::Stop, 60_000, length);
        assert_eq!(settings.time, 0..60_000);
        set_end(&mut settings, End::Start, 120_000, length);
        assert_eq!(settings.time, 120_000..120_000 + SHORTEST);
        set_end(&mut settings, End::Stop, 50_000, length);
        assert_eq!(settings.time, 50_000 - SHORTEST..50_000);
        set_end(&mut settings, End::Stop, length, length);
        assert_eq!(settings.time.end, u32::MAX);
        // A recording can be shorter than the shortest range.
        set_end(&mut settings, End::Start, 900, 1000);
        assert_eq!(settings.time.start, 0);
    }

    #[test]
    fn labels_are_round_and_stay_apart() {
        let begin = 1_798_233_756_123;
        for length in [900, 65_000, 3_600_000, 38_947_000, 400_000_000] {
            let mut ticks = ticks(begin, length, 800.0);
            ticks.sort_by(|(a, _), (b, _)| a.total_cmp(b));
            let is_apart = |pair: &[(f32, String)]| (pair[1].0 - pair[0].0) * 800.0 >= LABEL;
            assert!(ticks.windows(2).all(is_apart), "{length}: {ticks:?}");
        }
        let times = round_times(begin, 38_947_000, 12);
        assert!(
            times.len() > 8 && times.iter().all(|(_, text)| text.ends_with(":00")),
            "{times:?}"
        );
    }

    #[test]
    fn the_graph_goes_from_the_fewest_to_the_most() {
        let path = outline(&[30.0, 60.0, 45.0], 30.0, 60.0);
        assert_eq!(
            path,
            "M 0 1 L 0.0000 0.8000 L 0.5000 0.0000 L 1.0000 0.4000 L 1 1 Z"
        );
    }
}
