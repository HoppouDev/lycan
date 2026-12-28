//! Tells who came and went.

use std::time::Duration;

use lycan_recording::{Moment, PlayerId};

use super::diary::Visit;
use crate::text::{joined, left, long};

/// Is from how many people on they are only counted, such as after the server restarted.
pub(crate) const CROWD: usize = 6;

/// Tells that people came or went at the same moment.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Event {
    pub(crate) time: Moment,
    pub(crate) has_joined: bool,
    /// Has everyone with how long they were there, if that is known.
    pub(crate) people: Vec<(PlayerId, Option<Duration>)>,
}

impl Event {
    /// Writes what happened. A crowd is only counted.
    pub(crate) fn text<'a>(&self, name: impl Fn(PlayerId) -> &'a str) -> String {
        match (self.people.as_slice(), self.has_joined) {
            ([(player, _)], true) => joined(name(*player)),
            // Less than a second would show as no time at all.
            ([(player, Some(time))], false) if time.as_secs() > 0 => {
                format!("{} after {}", left(name(*player)), long(*time))
            }
            ([(player, _)], false) => left(name(*player)),
            (people, true) => format!("{} people joined", people.len()),
            (people, false) => format!("{} people left", people.len()),
        }
    }
}

/// Returns everything that happened, in the order of time.
pub(super) fn events(visits: &[Vec<Visit>]) -> Vec<Event> {
    let mut events = Vec::new();
    for (index, visits) in visits.iter().enumerate() {
        let Some(player) = PlayerId::new(index) else {
            break;
        };
        for visit in visits {
            let (start, end) = (*visit.time.start(), *visit.time.end());
            if visit.has_joined {
                events.push((start, true, player, None));
            }
            if visit.has_left {
                let time = visit.has_joined.then(|| end.since(start));
                events.push((end, false, player, time));
            }
        }
    }
    events.sort_unstable();
    let mut together = Vec::new();
    for group in events.chunk_by(|a, b| (a.0, a.1) == (b.0, b.1)) {
        // Fewer people get an entry each, because their names say more.
        let size = if group.len() >= CROWD { group.len() } else { 1 };
        together.extend(group.chunks(size).map(|people| {
            let (time, has_joined, ..) = people[0];
            let people = people.iter().map(|&(.., player, time)| (player, time));
            Event {
                time,
                has_joined,
                people: people.collect(),
            }
        }));
    }
    together
}

#[cfg(test)]
mod tests {
    use bevy::math::Vec3;
    use lycan_recording::MapId;
    use lycan_recording::samples::recording;

    use crate::recording::diary::Diary;
    use crate::recording::diary::samples::{at, diary};

    #[test]
    fn events_leave_out_who_was_there_from_start_to_end() {
        let diary = diary();
        let texts = |moment| -> Vec<String> {
            let events = diary.events(at(moment)).iter();
            events.map(|event| event.text(|_| "Anna")).collect()
        };
        assert_eq!(texts(3999), [""; 0]);
        assert_eq!(
            texts(20_000),
            ["Anna joined", "Anna left after 4 s", "Anna joined"]
        );
    }

    #[test]
    fn a_crowd_is_one_event() {
        let crowd: Vec<_> = (0..8).map(|player| (player, Vec3::ZERO)).collect();
        let captures = [
            (0, 0, &crowd[..]),
            (500, 0, &crowd[..]),
            (1000, 0, &crowd[..1]),
        ];
        let diary = Diary::read(&recording(&captures), MapId::default());
        let texts: Vec<_> = diary
            .events(at(1000))
            .iter()
            .map(|event| event.text(|_| "Anna"))
            .collect();
        assert_eq!(texts, ["7 people left"]);
    }
}
