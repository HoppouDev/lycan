//! Tells everything about whoever was picked last.

use std::time::Duration;

use bevy::prelude::*;
use lycan_recording::{Moment, PlayerId};
use lycan_window::{Friend, Person, Show};
use slint::{ComponentHandle, SharedString};

use super::{Front, model};
use crate::people::{Activity, Chosen, Now};
use crate::recording::Opened;
use crate::settings::{Settings, Viewpoint};
use crate::text::{SHORT, date, long};
use crate::view::View;

/// Shows the person, and who else is picked.
pub(super) fn show(
    front: NonSend<Front>,
    opened: Option<Res<Opened>>,
    now: Res<Now>,
    chosen: Res<Chosen>,
    settings: Res<Settings>,
    camera: Single<Ref<Transform>, With<View>>,
) {
    let (Some(window), Some(opened)) = (front.window(), opened) else {
        return;
    };
    let is_new = chosen.is_changed() || opened.is_changed();
    let is_other = now.is_changed() || settings.is_changed() || camera.is_changed();
    if !is_new && !is_other {
        return;
    }
    let show = window.global::<Show>();
    show.set_has_person(chosen.last().is_some());
    show.set_only_picked(settings.only_chosen);
    let Some(player) = chosen.last() else {
        return;
    };
    let mut person = about(&opened, &now, &settings, player);
    // The arrow points to where they are in the view, which the user turns.
    let right = camera.right();
    person.direction += (-right.z).atan2(right.x).to_degrees();
    show.set_person(person);
    if is_new {
        let friends = chosen.players().filter(|other| *other != player);
        let friends = friends.map(|player| Friend {
            player: player.index() as i32,
            name: opened.name(player).into(),
        });
        show.set_friends(model(friends));
    }
}

fn about(opened: &Opened, now: &Now, settings: &Settings, player: PlayerId) -> Person {
    let name = opened.name(player);
    let letter = name.chars().find(|letter| letter.is_alphanumeric());
    let letter = letter.or(name.chars().next()).unwrap_or_default();
    let total = opened.present.iter().find(|(other, _)| *other == player);
    let total = total.map_or(Duration::ZERO, |(_, total)| *total);
    let at = |moment| opened.date(moment, SHORT);
    let guest = opened.server().and_then(|place| place.guests.get(&player));
    let about = Person {
        name: opened.full_name(player).into(),
        letter: letter.to_uppercase().to_string().into(),
        is_you: player == PlayerId::YOU,
        total: match guest {
            Some(guest) if player != PlayerId::YOU => {
                format!("Ping {} ms", guest.ping.as_millis()).into()
            }
            _ => format!("{} in total", long(total)).into(),
        },
        is_followed: settings.viewpoint == Viewpoint::Follow,
        has_eyes: settings.viewpoint == Viewpoint::Eyes,
        ..default()
    };
    let Some(visit) = opened.diary.visit(player, now.moment) else {
        let nearest = opened.diary.nearest(player, now.moment);
        return Person {
            presence: absence(opened.diary.around(player, now.moment), at),
            nearest: nearest.map_or_else(SharedString::default, |time| at(time).into()),
            ..about
        };
    };
    let person = now.people.get(&player);
    let away = person.and_then(|person| person.away);
    let activity = person.map(|person| person.activity);
    Person {
        is_here: true,
        presence: {
            let start = match (visit.has_joined, guest) {
                (true, _) => at(*visit.time.start()),
                // The server remembers what was before the first capture.
                (false, Some(guest)) => date(guest.joined, SHORT),
                (false, None) => at(Moment::BEGIN),
            };
            match visit.has_left {
                true => format!("Here {start} to {}", at(*visit.time.end())).into(),
                false => format!("Here since {start}").into(),
            }
        },
        distance: away
            .map(|away| format!("{:.0} m from you", away.meters).into())
            .unwrap_or_default(),
        // Slint turns right from the top, and the angles of the game turn left from the right.
        direction: away.map_or(0.0, |away| 90.0 - away.direction),
        is_moving: matches!(activity, Some(Activity::Moving(_))),
        activity: activity.map_or_else(SharedString::default, doing),
        ..about
    }
}

/// Tells what someone does.
fn doing(activity: Activity) -> SharedString {
    match activity {
        Activity::Moving(speed) => format!("Moving at {speed:.1} m/s").into(),
        Activity::Still { time, .. } if time.as_secs() == 0 => "Standing still".into(),
        Activity::Still { time, at_least } => {
            let least = if at_least { "at least " } else { "" };
            format!("Still for {least}{}", long(time)).into()
        }
    }
}

/// Tells when someone who is not here left and comes.
fn absence(
    (last, next): (Option<Moment>, Option<Moment>),
    at: impl Fn(Moment) -> String,
) -> SharedString {
    match (last, next) {
        (Some(last), Some(next)) => format!("Left {}, back {}", at(last), at(next)).into(),
        (Some(last), None) => format!("Left at {}", at(last)).into(),
        (None, Some(next)) => format!("Joins at {}", at(next)).into(),
        (None, None) => SharedString::default(),
    }
}
