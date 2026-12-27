//! Lists everyone, with whoever is here at the shown moment first, and tells who came and left.

use std::cmp::Ordering;
use std::time::Duration;

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::window::RequestRedraw;
use lycan_window::{Event, Row, Show};
use slint::ComponentHandle;

use super::{Front, fill, model};
use crate::now::Now;
use crate::people::{Chosen, YOU};
use crate::playback::Playback;
use crate::recording::Opened;
use crate::text::{SHORT, date, long};

/// Is how long an order that changes all the time is kept, so that rows can be read.
const CALM: Duration = Duration::from_secs(5);
/// Is the number of a row that is a title and not a player.
const TITLE: i32 = -1;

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

/// Has what the list can be sorted by, in the order of its menu.
pub(crate) const SORTS: [Sort; 3] = [Sort::Name, Sort::Distance, Sort::Total];

/// Has the people in the order of the list.
#[derive(Debug, Default, Resource)]
pub(crate) struct List {
    /// Has everyone who matches the search.
    order: Vec<u16>,
    /// Counts the people above the title of those who are not here.
    above: usize,
    /// Counts who is here.
    here: usize,
    sort: Sort,
    search: String,
    /// Is the last order, which is kept for a while.
    ranks: HashMap<u16, usize>,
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
    pub(crate) fn from(&self, last: Option<u16>, by: i32) -> Option<u16> {
        let end = self.order.len().checked_sub(1)?;
        let at = last.and_then(|last| self.order.iter().position(|player| *player == last));
        let to = match at {
            Some(at) => at.saturating_add_signed(by as isize),
            // The first row is the player who recorded, whom nobody has to look for.
            None => usize::from(self.order[0] == YOU),
        };
        Some(self.order[to.min(end)])
    }

    /// Returns the row of someone, which counts the title.
    fn row(&self, player: u16) -> Option<usize> {
        let at = self.order.iter().position(|other| *other == player)?;
        Some(at + usize::from(at >= self.above))
    }

    /// Puts people in order, who come sorted by name.
    fn arrange(&mut self, mut people: Vec<Listed>, keeps_ranks: bool) {
        if keeps_ranks {
            let last = |listed: &Listed| self.ranks.get(&listed.player).copied();
            people.sort_by_key(|listed| last(listed).unwrap_or(usize::MAX));
        } else {
            people.sort_by(|a, b| compare(a, b, self.sort));
            let ranks = people.iter().zip(0..);
            self.ranks = ranks.map(|(listed, rank)| (listed.player, rank)).collect();
        }
        people.sort_by_key(|listed| (listed.player != YOU, !listed.is_here));
        let is_above = |listed: &&Listed| listed.player == YOU || listed.is_here;
        self.above = people.iter().take_while(is_above).count();
        self.here = people.iter().filter(|listed| listed.is_here).count();
        self.order = people.iter().map(|listed| listed.player).collect();
        self.is_stale = false;
    }
}

/// Is what the order depends on.
#[derive(Clone, Debug)]
struct Listed {
    player: u16,
    /// Is in lower case.
    name: String,
    is_here: bool,
    /// Is missing when they are not here.
    away: Option<f32>,
    total: f32,
}

/// Compares two people, with missing values last.
fn compare(a: &Listed, b: &Listed, sort: Sort) -> Ordering {
    match (sort, a.away, b.away) {
        (Sort::Name, ..) => a.name.cmp(&b.name),
        (Sort::Total, ..) => b.total.total_cmp(&a.total),
        (Sort::Distance, Some(a), Some(b)) => a.total_cmp(&b),
        (Sort::Distance, a, b) => b.is_some().cmp(&a.is_some()),
    }
}

/// Lists what the user searches.
pub(super) fn search(mut asked: MessageReader<Search>, mut list: ResMut<List>) {
    if let Some(Search(text)) = asked.read().last() {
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
    mut last: Local<Option<(u64, u32)>>,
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
    let keeps_ranks = changes_often && is_early && !list.is_stale && !is_other;
    if !keeps_ranks {
        list.sorted = time.elapsed();
    }
    list.arrange(people, keeps_ranks);
}

/// Tells when someone who is not here was here, or will be.
fn when(opened: &Opened, player: u16, moment: u32) -> String {
    let at = |time: u32| date(opened.begin + u64::from(time), SHORT);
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
    mut last: Local<Option<u16>>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    let (Some(window), Some(opened)) = (front.window(), opened) else {
        return;
    };
    if !list.is_changed() && !chosen.is_changed() {
        return;
    }
    let totals: HashMap<u16, f32> = opened.present.iter().copied().collect();
    let row = |player: &u16| {
        let person = now.people.get(player);
        let note = match (list.sort, person) {
            (Sort::Total, _) => {
                let total = totals.get(player).copied().unwrap_or_default();
                long(total as u64)
            }
            (_, Some(person)) => person
                .away
                .map(|away| format!("{:.0} m", away.meters))
                .unwrap_or_default(),
            (_, None) => when(&opened, *player, now.moment),
        };
        let name = match *player {
            YOU => format!("{} (you)", opened.name(YOU)),
            player => opened.name(player).to_owned(),
        };
        Row {
            player: i32::from(*player),
            name: name.into(),
            note: note.into(),
            is_here: person.is_some(),
            is_picked: chosen.contains(*player),
        }
    };
    let (above, below) = list.order.split_at(list.above);
    let title = (!below.is_empty()).then(|| Row {
        player: TITLE,
        name: format!("{} not here", below.len()).into(),
        ..default()
    });
    let rows = above.iter().map(row).chain(title);
    let rows = rows.chain(below.iter().map(row)).collect();
    let show = window.global::<Show>();
    fill(&show.get_rows(), rows, &mut redraw);
    show.set_people_count(opened.present.len() as i32);
    show.set_order(list.sort as i32);
    let away = list.order.len() - list.here;
    let place = opened.live.as_ref().and_then(|live| live.server.as_ref());
    let here = match place {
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
    if std::mem::replace(&mut *last, chosen.last()) != chosen.last()
        && let Some(row) = chosen.last().and_then(|player| list.row(player))
    {
        window.invoke_show_row(row as i32);
    }
}

/// Lists everyone who came and left, and keeps what happens now in the middle.
pub(super) fn show_events(
    front: NonSend<Front>,
    opened: Option<Res<Opened>>,
    playback: Res<Playback>,
) {
    let (Some(window), Some(opened)) = (front.window(), opened) else {
        return;
    };
    let show = window.global::<Show>();
    if opened.is_changed() {
        let events = opened.diary.events(u32::MAX).iter().map(|event| Event {
            time: date(opened.begin + u64::from(event.time), SHORT).into(),
            text: event.text(|player| opened.name(player)).into(),
            has_joined: event.has_joined,
        });
        show.set_events(model(events));
    }
    let next = opened.diary.events(playback.moment as u32).len() as i32;
    if opened.is_changed() || show.get_next_event() != next {
        show.set_next_event(next);
        window.invoke_show_event(next);
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Arc;

    use super::*;
    use crate::now::Person;
    use crate::steps::tests::recording;
    use crate::words::{Activity, Away};

    fn listed(player: u16, away: Option<f32>, total: f32) -> Listed {
        Listed {
            player,
            name: player.to_string(),
            is_here: away.is_some(),
            away,
            total,
        }
    }

    #[test]
    fn you_are_first_and_then_whoever_is_here() {
        let people = vec![
            listed(1, None, 5.0),
            listed(2, Some(9.0), 1.0),
            listed(3, Some(3.0), 9.0),
            listed(4, None, 7.0),
            listed(YOU, None, 2.0),
        ];
        for (sort, order) in [
            (Sort::Name, [YOU, 2, 3, 1, 4]),
            (Sort::Distance, [YOU, 3, 2, 1, 4]),
            (Sort::Total, [YOU, 3, 2, 4, 1]),
        ] {
            let mut list = List { sort, ..default() };
            list.arrange(people.clone(), false);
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
            vec![listed(1, Some(2.0), 0.0), listed(2, Some(5.0), 0.0)],
            false,
        );
        let moved = vec![listed(1, Some(7.0), 0.0), listed(2, Some(5.0), 0.0)];
        list.arrange(moved.clone(), true);
        assert_eq!(list.order, [1, 2]);
        list.arrange(moved, false);
        assert_eq!(list.order, [2, 1]);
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
            Opened::new(PathBuf::new(), Arc::new(recording), 0, None).unwrap()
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
                .extend([(1, away(meters[0])), (2, away(meters[1]))]);
            app.insert_resource(open(begin)).insert_resource(now);
            app.update();
            app.world().resource::<List>().order.clone()
        };
        assert_eq!(order(1000, [2.0, 5.0]), [1, 2]);
        assert_eq!(order(1000, [7.0, 5.0]), [1, 2]);
        assert_eq!(order(2000, [7.0, 5.0]), [2, 1]);
    }

    #[test]
    fn walking_through_the_list_stops_at_its_ends() {
        let list = List {
            order: vec![YOU, 8, 3, 5],
            ..default()
        };
        assert_eq!(list.from(None, 1), Some(8));
        assert_eq!(list.from(Some(8), 1), Some(3));
        assert_eq!(list.from(Some(5), 1), Some(5));
        assert_eq!(list.from(Some(YOU), -1), Some(YOU));
        assert_eq!(list.from(Some(YOU), 2), Some(3));
        assert_eq!(list.from(Some(3), 30), Some(5));
        assert_eq!(List::default().from(None, 1), None);
    }
}
