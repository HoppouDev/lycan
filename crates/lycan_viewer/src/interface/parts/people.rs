//! Lists everyone, with whoever is here at the shown moment first, and tells who came and left.

use std::cmp::Ordering;
use std::time::Duration;

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::window::RequestRedraw;
use lycan_recording::{MapId, Moment, PlayerId, UnixTime};
use lycan_window::{Event, Row, Show};
use slint::ComponentHandle;

use super::{Front, fill};
use crate::objects::Inspector;
use crate::people::{Chosen, Now};
use crate::playback::Playback;
use crate::recording::Opened;
use crate::text::{SHORT, long};

/// Is how long an order that changes all the time is kept, so that rows can be read.
pub(super) const CALM: Duration = Duration::from_secs(5);
/// Is the number of a row that is only a title.
pub(super) const TITLE: i32 = -1;

/// Has what the list can be sorted by, in the order of its menu.
pub(crate) const SORTS: [Sort; 3] = [Sort::Name, Sort::Distance, Sort::Total];

/// Asks for everyone whose name contains a text.
#[derive(Debug, Message)]
pub(crate) struct Search(pub(crate) String);

/// Is what the list is sorted by.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum Sort {
    #[default]
    Name,
    /// Has the nearest first.
    Distance,
    /// Has whoever was here the longest first.
    Total,
}

/// Has the people in the order of the list.
#[derive(Debug, Default, Resource)]
pub(crate) struct List {
    /// Has everyone who matches the search.
    order: Vec<PlayerId>,
    /// Counts the people above the title of those who are not here.
    above: usize,
    /// Counts who is here.
    here: usize,
    sort: Sort,
    search: String,
    /// Is the last order, which is kept for a while.
    ranks: HashMap<PlayerId, usize>,
    sorted: Duration,
    /// Is set when the user asked for something else, which can't wait.
    is_stale: bool,
}

impl List {
    pub(crate) fn search(&self) -> &str {
        &self.search
    }

    /// Lists only people whose name contains a text.
    pub(crate) fn find(&mut self, search: String) {
        if self.search != search {
            self.search = search;
            self.is_stale = true;
        }
    }

    pub(crate) fn sort(&mut self, sort: Sort) {
        self.sort = sort;
        self.is_stale = true;
    }

    /// Returns who is some rows from a person, or the first one when nobody is picked.
    pub(crate) fn from(&self, last: Option<PlayerId>, by: i32) -> Option<PlayerId> {
        let end = self.order.len().checked_sub(1)?;
        let at = last.and_then(|last| self.order.iter().position(|player| *player == last));
        let to = match at {
            Some(at) => at.saturating_add_signed(by as isize),
            // The first row is the player who recorded, whom nobody has to look for.
            None => usize::from(self.order[0] == PlayerId::YOU),
        };
        Some(self.order[to.min(end)])
    }

    /// Returns the row of someone, which counts the title.
    fn row(&self, player: PlayerId) -> Option<usize> {
        let at = self.order.iter().position(|other| *other == player)?;
        Some(at + usize::from(at >= self.above))
    }

    /// Puts people in order, who come sorted by name.
    fn arrange(&mut self, mut people: Vec<Listed>, order: Order) {
        match order {
            Order::Kept => {
                let last = |listed: &Listed| self.ranks.get(&listed.player).copied();
                people.sort_by_key(|listed| last(listed).unwrap_or(usize::MAX));
            }
            Order::New => {
                people.sort_by(|a, b| compare(a, b, self.sort));
                let ranks = people.iter().zip(0..);
                self.ranks = ranks.map(|(listed, rank)| (listed.player, rank)).collect();
            }
        }
        people.sort_by_key(|listed| (listed.player != PlayerId::YOU, !listed.is_here));
        let is_above = |listed: &&Listed| listed.player == PlayerId::YOU || listed.is_here;
        self.above = people.iter().take_while(is_above).count();
        self.here = people.iter().filter(|listed| listed.is_here).count();
        self.order = people.iter().map(|listed| listed.player).collect();
        self.is_stale = false;
    }
}

/// Tells whether people move to other rows.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Order {
    /// Keeps the rows of the last order.
    Kept,
    New,
}

/// Is what the order depends on.
#[derive(Clone, Debug)]
struct Listed {
    player: PlayerId,
    /// Is in lower case.
    name: String,
    is_here: bool,
    /// Is missing when they are not here.
    away: Option<f32>,
    total: Duration,
}

/// Compares two people, with missing values last.
fn compare(a: &Listed, b: &Listed, sort: Sort) -> Ordering {
    match (sort, a.away, b.away) {
        (Sort::Name, ..) => a.name.cmp(&b.name),
        (Sort::Total, ..) => b.total.cmp(&a.total),
        (Sort::Distance, Some(a), Some(b)) => a.total_cmp(&b),
        (Sort::Distance, a, b) => b.is_some().cmp(&a.is_some()),
    }
}

/// Lists what the user searches.
pub(super) fn search(
    mut asked: MessageReader<Search>,
    inspector: Res<Inspector>,
    mut list: ResMut<List>,
) {
    if let Some(Search(text)) = asked.read().last()
        && !inspector.is_open
    {
        list.find(text.trim().to_lowercase());
    }
}

/// Puts everyone in order again.
pub(super) fn arrange(
    opened: Option<Res<Opened>>,
    now: Res<Now>,
    playback: Res<Playback>,
    time: Res<Time<Real>>,
    mut list: ResMut<List>,
    mut last: Local<Option<(UnixTime, MapId)>>,
) {
    let Some(opened) = opened else {
        return;
    };
    if !list.is_stale && !now.is_changed() && !opened.is_changed() {
        return;
    }
    let everyone = opened.present.iter().map(|&(player, total)| {
        let person = now.people.get(&player);
        Listed {
            player,
            name: opened.name(player).to_lowercase(),
            is_here: person.is_some(),
            away: person.and_then(|person| Some(person.away?.meters)),
            total,
        }
    });
    let mut people: Vec<Listed> = everyone
        .filter(|listed| listed.name.contains(&list.search))
        .collect();
    people.sort_by(|a, b| a.name.cmp(&b.name));
    // The running game is replaced all the time, but stays the same recording.
    let shown = Some((opened.begin, opened.map));
    let is_other = std::mem::replace(&mut *last, shown) != shown;
    let is_early = time.elapsed().saturating_sub(list.sorted) < CALM;
    let changes_often = list.sort == Sort::Distance && playback.is_playing;
    let is_kept = changes_often && is_early && !list.is_stale && !is_other;
    let order = if is_kept { Order::Kept } else { Order::New };
    if order == Order::New {
        list.sorted = time.elapsed();
    }
    list.arrange(people, order);
}

/// Tells when someone who is not here was here, or will be.
fn when(opened: &Opened, player: PlayerId, moment: Moment) -> String {
    let at = |moment| opened.date(moment, SHORT);
    match opened.diary.around(player, moment) {
        (Some(_), Some(next)) => format!("back {}", at(next)),
        (None, Some(next)) => format!("joins {}", at(next)),
        (Some(last), None) => format!("left {}", at(last)),
        (None, None) => String::new(),
    }
}

/// Fills the rows, and scrolls to someone who was picked.
pub(super) fn show(
    front: NonSend<Front>,
    opened: Option<Res<Opened>>,
    now: Res<Now>,
    list: Res<List>,
    chosen: Res<Chosen>,
    mut last: Local<Option<PlayerId>>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    let (Some(window), Some(opened)) = (front.window(), opened) else {
        return;
    };
    if !list.is_changed() && !chosen.is_changed() {
        return;
    }
    let totals: HashMap<PlayerId, Duration> = opened.present.iter().copied().collect();
    let row = |player: &PlayerId| {
        let person = now.people.get(player);
        let away = person.and_then(|person| person.away);
        let note = match (list.sort, person) {
            (Sort::Total, _) => long(totals.get(player).copied().unwrap_or_default()),
            (_, Some(_)) => away.map_or_else(String::new, |away| format!("{:.0} m", away.meters)),
            (_, None) => when(&opened, *player, now.moment),
        };
        Row {
            number: player.index() as i32,
            is_you: *player == PlayerId::YOU,
            name: opened.full_name(*player).into(),
            note: note.into(),
            is_here: person.is_some(),
            is_picked: chosen.contains(*player),
        }
    };
    let (above, below) = list.order.split_at(list.above);
    let title = (!below.is_empty()).then(|| Row {
        number: TITLE,
        name: format!("{} not here", below.len()).into(),
        ..default()
    });
    let rows = above.iter().map(row).chain(title);
    let rows = rows.chain(below.iter().map(row)).collect();
    let show = window.global::<Show>();
    fill(&show.get_rows(), rows, &mut redraw);
    show.set_people_count(opened.present.len() as i32);
    show.set_order(list.sort as i32);
    show_counts(&show, &list, &opened);
    if std::mem::replace(&mut *last, chosen.last()) != chosen.last()
        && let Some(row) = chosen.last().and_then(|player| list.row(player))
    {
        window.invoke_show_row(row as i32);
    }
}

/// Tells how many people are here, and how many the search found.
fn show_counts(show: &Show, list: &List, opened: &Opened) {
    let away = list.order.len() - list.here;
    let here = match opened.server() {
        // Some of them may still load, and then they are nowhere on the map.
        Some(place) => format!("{} of {} online", place.people, place.most_people),
        None => format!("{} here", list.here),
    };
    show.set_here(here.as_str().into());
    show.set_found(match (list.search.is_empty(), away) {
        (true, 0) => show.get_here(),
        (true, away) => format!("{here}, {away} not here").into(),
        (false, _) => format!("{} found", list.order.len()).into(),
    });
}

/// Lists everyone who came and left, and keeps what happens now in the middle.
pub(super) fn show_events(
    front: NonSend<Front>,
    opened: Option<Res<Opened>>,
    playback: Res<Playback>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    let (Some(window), Some(opened)) = (front.window(), opened) else {
        return;
    };
    let show = window.global::<Show>();
    if opened.is_changed() {
        let events = opened.diary.events(Moment::MAX).iter().map(|event| Event {
            time: opened.date(event.time, SHORT).into(),
            text: event.text(|player| opened.name(player)).into(),
            has_joined: event.has_joined,
        });
        fill(&show.get_events(), events.collect(), &mut redraw);
    }
    let next = opened.diary.events(playback.moment.into()).len() as i32;
    if opened.is_changed() || show.get_next_event() != next {
        show.set_next_event(next);
        window.invoke_show_event(next);
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Arc;

    use lycan_recording::samples::recording;

    use super::*;
    use crate::people::Activity;
    use crate::people::now::{Away, Person};

    /// Is the player at this computer.
    const YOU: u16 = 0;

    fn listed(player: u16, away: Option<f32>, total: u64) -> Listed {
        Listed {
            player: player.into(),
            name: player.to_string(),
            is_here: away.is_some(),
            away,
            total: Duration::from_secs(total),
        }
    }

    #[test]
    fn you_are_first_and_then_whoever_is_here() {
        let people = vec![
            listed(1, None, 5),
            listed(2, Some(9.0), 1),
            listed(3, Some(3.0), 9),
            listed(4, None, 7),
            listed(YOU, None, 2),
        ];
        for (sort, order) in [
            (Sort::Name, [YOU, 2, 3, 1, 4]),
            (Sort::Distance, [YOU, 3, 2, 1, 4]),
            (Sort::Total, [YOU, 3, 2, 4, 1]),
        ] {
            let mut list = List { sort, ..default() };
            let order = order.map(PlayerId::from);
            list.arrange(people.clone(), Order::New);
            assert_eq!(list.order, order, "{sort:?}");
            assert_eq!((list.above, list.here), (3, 2));
            // The title is between those who are here and the others.
            assert_eq!(
                [order[2], order[3]].map(|p| list.row(p)),
                [Some(2), Some(4)]
            );
        }
    }

    #[test]
    fn a_calm_order_keeps_everyone_in_place() {
        let mut list = List {
            sort: Sort::Distance,
            ..default()
        };
        list.arrange(
            vec![listed(1, Some(2.0), 0), listed(2, Some(5.0), 0)],
            Order::New,
        );
        let moved = vec![listed(1, Some(7.0), 0), listed(2, Some(5.0), 0)];
        list.arrange(moved.clone(), Order::Kept);
        assert_eq!(list.order, [1, 2].map(PlayerId::from));
        list.arrange(moved, Order::New);
        assert_eq!(list.order, [2, 1].map(PlayerId::from));
    }

    #[test]
    fn a_running_game_that_grows_keeps_the_order() {
        let away = |meters| Person {
            activity: Activity::Moving(1.0),
            away: Some(Away {
                meters,
                direction: 0.0,
            }),
            place: Vec3::ZERO,
            facing: 0.0,
        };
        let open = |begin| {
            let people = [(1, Vec3::ZERO), (2, Vec3::ONE)];
            let recording = recording(&[(begin, 0, &people), (begin + 100, 0, &people)]);
            Opened::new(PathBuf::new(), Arc::new(recording), MapId::default()).unwrap()
        };
        let mut app = App::new();
        app.init_resource::<Time<Real>>()
            .init_resource::<Playback>()
            .insert_resource(List {
                sort: Sort::Distance,
                ..default()
            })
            .add_systems(Update, arrange);
        app.world_mut().resource_mut::<Playback>().is_playing = true;
        let mut order = |begin, meters: [f32; 2]| {
            let mut now = Now::default();
            now.people
                .extend([(1.into(), away(meters[0])), (2.into(), away(meters[1]))]);
            app.insert_resource(open(begin)).insert_resource(now);
            app.update();
            let order = app.world().resource::<List>().order.iter();
            order.map(|player| player.index()).collect::<Vec<_>>()
        };
        assert_eq!(order(1000, [2.0, 5.0]), [1, 2]);
        assert_eq!(order(1000, [7.0, 5.0]), [1, 2]);
        assert_eq!(order(2000, [7.0, 5.0]), [2, 1]);
    }

    #[test]
    fn walking_through_the_list_stops_at_its_ends() {
        let list = List {
            order: [YOU, 8, 3, 5].map(PlayerId::from).to_vec(),
            ..default()
        };
        let from = |last: Option<u16>, by| {
            let to = list.from(last.map(PlayerId::from), by);
            to.map(PlayerId::index)
        };
        assert_eq!(from(None, 1), Some(8));
        assert_eq!(from(Some(8), 1), Some(3));
        assert_eq!(from(Some(5), 1), Some(5));
        assert_eq!(from(Some(YOU), -1), Some(0));
        assert_eq!(from(Some(YOU), 2), Some(3));
        assert_eq!(from(Some(3), 30), Some(5));
        assert_eq!(List::default().from(None, 1), None);
    }
}
