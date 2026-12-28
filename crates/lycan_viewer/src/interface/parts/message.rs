//! Tells what is open, and what the program does.

use std::time::Duration;

use bevy::prelude::*;
use bevy::window::RequestRedraw;
use lycan_window::{Note, Show};
use slint::ComponentHandle;

use super::Front;
use crate::people::Chosen;
use crate::recording::Opened;
use crate::settings::{Settings, Viewpoint};
use crate::status::Status;
use crate::text::{date, long, readable};
use crate::workshop::Workshop;

/// Is after how long building voxels is worth a message.
const SLOW: Duration = Duration::from_millis(700);

/// Tells what is open.
pub(super) fn show_title(front: NonSend<Front>, opened: Option<Res<Opened>>) {
    let Some(window) = front.window() else {
        return;
    };
    let show = window.global::<Show>();
    show.set_has_recording(opened.is_some());
    show.set_has_game(opened.as_ref().is_some_and(|opened| opened.live.is_some()));
    let Some(opened) = opened.filter(|opened| opened.is_changed()) else {
        return;
    };
    let map = opened.map_name();
    if opened.live.is_some() {
        let place = opened.server();
        let place = place.map(|place| format!(" on {}", readable(&place.name)));
        show.set_title("Live".into());
        show.set_subtitle(format!("{map}{}", place.unwrap_or_default()).into());
        return;
    }
    show.set_title(date(opened.begin, "Recording of %-d %B, %H:%M").into());
    show.set_subtitle(format!("{map}, {}", long(opened.end.since_begin())).into());
}

/// Shows the [`Status`].
#[expect(
    clippy::too_many_arguments,
    reason = "Bevy gives systems everything they use as a parameter"
)]
pub(super) fn show_status(
    front: NonSend<Front>,
    status: Res<Status>,
    settings: Res<Settings>,
    chosen: Res<Chosen>,
    opened: Option<Res<Opened>>,
    workshop: Option<Res<Workshop>>,
    time: Res<Time<Real>>,
    mut busy: Local<Option<Duration>>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    let Some(window) = front.window() else {
        return;
    };
    let is_busy = workshop.is_some_and(|workshop| workshop.is_busy());
    let since = is_busy.then(|| *busy.get_or_insert(time.elapsed()));
    *busy = since;
    let is_slow = since.is_some_and(|since| time.elapsed().saturating_sub(since) > SLOW);
    if is_busy && !is_slow {
        // Otherwise nothing would notice that it takes long.
        redraw.write(RequestRedraw);
    }
    let show = window.global::<Show>();
    let eyes = (settings.viewpoint == Viewpoint::Eyes).then(|| chosen.last());
    let seeing = eyes.flatten().zip(opened);
    let seeing = seeing.map(|(player, opened)| format!("Their view: {}", opened.name(player)));
    let saved = match &*status {
        Status::Saved(path) => format!("Saved {}", path.display()),
        _ => String::new(),
    };
    let speed = match *status {
        // Each notch of the wheel has to show.
        Status::Speed(speed @ ..10.0) => format!("Flying at {speed:.1} m/s"),
        Status::Speed(speed) => format!("Flying at {speed:.0} m/s"),
        _ => String::new(),
    };
    let (note, text) = match &*status {
        Status::Working(text) => (Note::Working, text.as_str()),
        Status::Painting(share) => {
            show.set_note_share(*share);
            (Note::Painting, "Painting the picture")
        }
        Status::Problem(text) => (Note::Problem, text.as_str()),
        Status::Jumped(text) => (Note::Jumped, text.as_str()),
        Status::Saved(_) => (Note::Saved, saved.as_str()),
        Status::Hint(text) => (Note::Hint, text.as_str()),
        Status::Speed(_) => (Note::Speed, speed.as_str()),
        Status::Done(text) => (Note::Done, text.as_str()),
        Status::Idle if is_slow => (Note::Working, "Building voxels"),
        // The world gives no hint that it is seen by someone else.
        Status::Idle => match &seeing {
            Some(text) => (Note::Seeing, text.as_str()),
            None => (Note::None, ""),
        },
    };
    show.set_note_text(text.into());
    show.set_note(note);
}
