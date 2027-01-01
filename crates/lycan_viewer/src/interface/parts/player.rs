//! Shows the time of the recording, with the moment and the range that voxels show.

use std::fmt::Write;
use std::time::Duration;

use bevy::prelude::*;
use bevy::window::RequestRedraw;
use jiff::Timestamp;
use jiff::tz::TimeZone;
use lycan_recording::{Moment, UnixTime};
use lycan_window::{Show, Span, Tick};
use slint::{ComponentHandle, SharedString};

use super::{Front, fill, model};
use crate::people::Chosen;
use crate::playback::Playback;
use crate::recording::{GRAPH, Opened, count};
use crate::settings::Settings;
use crate::text::{EXACT, SHORT, date};

/// Are the speeds from slow to fast.
pub(crate) const SPEEDS: [f32; 5] = [1.0, 10.0, 60.0, 300.0, 1000.0];
/// Is the shortest range, so that both ends stay apart.
const SHORTEST: Duration = Duration::from_secs(10);
/// Are the times between two labels in seconds.
const STEPS: [i64; 9] = [10, 60, 300, 600, 1800, 3600, 7200, 21_600, 86_400];
/// Is the room for a label with a gap, in pixels.
const LABEL: f32 = 64.0;
/// Is how high the graph is where the fewest people were, so that it is still visible.
const LOWEST: f32 = 0.2;
/// Is the smallest difference that fills the graph, because one person more is no crowd.
const CROWD: f32 = 7.0;

/// Is the moment under the mouse.
#[derive(Debug, Default, Resource)]
pub(crate) struct Hovered(pub(crate) Option<Moment>);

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
pub(crate) fn set_end(settings: &mut Settings, end: End, moment: Moment, last: Moment) {
    let stop = settings.time.end.min(last);
    let (start, stop) = match end {
        End::Start => {
            let start = moment.min(last.before(SHORTEST));
            (start, stop.max(start + SHORTEST))
        }
        End::Stop => {
            let stop = moment.max(Moment::BEGIN + SHORTEST);
            (settings.time.start.min(stop.before(SHORTEST)), stop)
        }
    };
    // The last capture belongs to the range as well.
    settings.time = start..if stop >= last { Moment::MAX } else { stop };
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
    let at = |moment, format| opened.date(moment, format).into();
    let moment = Moment::from(playback.moment);
    show.set_is_playing(playback.is_playing);
    show.set_is_live(playback.is_live);
    show.set_length(opened.end.as_millis() as i32);
    // Each other place would draw the window again, also when it is in the same pixel.
    let width = window.get_timeline_width().max(1.0) * window.window().scale_factor();
    let place = opened.share(moment).min(1.0);
    show.set_moment((place * width).round() / width);
    show.set_time(at(moment, EXACT));
    show.set_date(at(moment, "%-d %B"));
    let speed = SPEEDS.iter().position(|speed| *speed == settings.speed);
    show.set_speed(speed.unwrap_or_default() as i32);
    if let Some(moment) = hovered.0 {
        let time: SharedString = at(moment, EXACT);
        let people = count(&opened.recording, opened.map, opened.time(moment));
        show.set_hovered(opened.share(moment));
        show.set_hover_text(format!("{time}, {people} online").into());
    }
}

/// Draws how many people were online, and writes the times below.
pub(super) fn draw(
    front: NonSend<Front>,
    opened: Option<Res<Opened>>,
    mut last: Local<f32>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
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
        let time = opened.begin + opened.end.since_begin().mul_f32(place);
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
        let ticks = ticks(opened.begin, opened.end, width);
        let ticks = ticks.into_iter().map(|(place, text)| Tick {
            place,
            text: text.into(),
        });
        fill(&show.get_ticks(), ticks.collect(), &mut redraw);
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
    let range = settings.range(playback.moment);
    let end = range.end.min(opened.end);
    show.set_range(Span {
        from: opened.share(range.start),
        to: opened.share(end),
    });
    show.set_is_growing(settings.grows);
    let at = |moment| opened.date(moment, SHORT);
    show.set_range_text(match (settings.time.start, settings.time.end) {
        (Moment::BEGIN, Moment::MAX) => "Voxels: all time".into(),
        (start, end) => format!("{}\u{2013}{}", at(start), at(end.min(opened.end))).into(),
    });
}

/// Shows when the picked person was here.
pub(super) fn show_visits(
    front: NonSend<Front>,
    opened: Option<Res<Opened>>,
    chosen: Res<Chosen>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    let (Some(window), Some(opened)) = (front.window(), opened) else {
        return;
    };
    if !opened.is_changed() && !chosen.is_changed() {
        return;
    }
    let visits = chosen.last().map(|player| opened.diary.visits(player));
    let visits = visits.unwrap_or_default().iter().map(|visit| Span {
        from: opened.share(*visit.time.start()),
        to: opened.share(*visit.time.end()),
    });
    let show = window.global::<Show>();
    fill(&show.get_visits(), visits.collect(), &mut redraw);
}

/// Returns both ends and round times between them with their place from 0 to 1, as many as fit.
fn ticks(begin: UnixTime, end: Moment, width: f32) -> Vec<(f32, String)> {
    let mut ticks = vec![(0.0, date(begin, SHORT))];
    if width >= 2.0 * LABEL {
        ticks.push((1.0, date(begin + end.since_begin(), SHORT)));
    }
    let room = LABEL / width.max(1.0);
    let has_room = |(place, _): &(f32, String)| (room..=1.0 - room).contains(place);
    let round = round_times(begin, end, (width / LABEL) as usize);
    ticks.extend(round.into_iter().filter(has_room));
    ticks
}

/// Returns round times with their place from 0 to 1, at most `most` of them.
fn round_times(begin: UnixTime, end: Moment, most: usize) -> Vec<(f32, String)> {
    let length = i64::from(end.as_millis());
    let seconds = length / 1000;
    let step = STEPS.into_iter().find(|step| seconds / step <= most as i64);
    let (Some(step), true) = (step, length > 0) else {
        return Vec::new();
    };
    let begin = begin.as_millis() as i64;
    let zone = TimeZone::system();
    // Times are round where this computer is.
    let start = Timestamp::from_millisecond(begin).unwrap_or_default();
    let offset = i64::from(zone.to_offset(start).seconds());
    let first = (begin / 1000 + offset).div_euclid(step) + 1;
    let times = (first..).map(|index| (index * step - offset) * 1000);
    let times = times.take_while(|time| *time < begin + length);
    let format = if step < 60 { EXACT } else { SHORT };
    times
        .map(|time| {
            let share = (time - begin) as f32 / length as f32;
            (share, date(UnixTime::from_millis(time as u64), format))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_end_pushes_the_other_one_along() {
        let mut settings = Settings::default();
        let [seconds, hour] = [1, 3600].map(Duration::from_secs);
        let (at, last) = (
            |count| Moment::BEGIN + seconds * count,
            Moment::BEGIN + hour,
        );
        set_end(&mut settings, End::Stop, at(60), last);
        assert_eq!(settings.time, at(0)..at(60));
        set_end(&mut settings, End::Start, at(120), last);
        assert_eq!(settings.time, at(120)..at(120) + SHORTEST);
        set_end(&mut settings, End::Stop, at(50), last);
        assert_eq!(settings.time, at(50).before(SHORTEST)..at(50));
        set_end(&mut settings, End::Stop, last, last);
        assert_eq!(settings.time.end, Moment::MAX);
        // A recording can be shorter than the shortest range.
        let short = Moment::from_millis(1000);
        set_end(&mut settings, End::Start, Moment::from_millis(900), short);
        assert_eq!(settings.time.start, Moment::BEGIN);
    }

    #[test]
    fn labels_are_round_and_stay_apart() {
        let begin = UnixTime::from_millis(1_798_233_756_123);
        for length in [900, 65_000, 3_600_000, 38_947_000, 400_000_000] {
            let mut ticks = ticks(begin, Moment::from_millis(length), 800.0);
            ticks.sort_by(|(a, _), (b, _)| a.total_cmp(b));
            let is_apart = |pair: &[(f32, String)]| (pair[1].0 - pair[0].0) * 800.0 >= LABEL;
            assert!(ticks.windows(2).all(is_apart), "{length}: {ticks:?}");
        }
        let times = round_times(begin, Moment::from_millis(38_947_000), 12);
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
