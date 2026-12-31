//! Lists the objects of the map, with those first that someone changed, and tells about the picked one.

use std::time::Duration;

use bevy::prelude::*;
use bevy::window::RequestRedraw;
use lycan_render::Objects;
use lycan_window::{Object, Row, Show};
use slint::{ComponentHandle, SharedString};

use super::people::{CALM, Search, TITLE};
use super::{Front, fill};
use crate::map::Reading;
use crate::objects::remote::{Reach, Remote};
use crate::objects::{Inspector, angles, size};
use crate::view::View;

/// Has what the list can be sorted by, in the order of its menu.
pub(crate) const SORTS: [Sort; 2] = [Sort::Name, Sort::Distance];

/// Is how many letters of a name fit into a row.
const LONGEST: usize = 28;
/// Is how many letters at the end of a long name are kept.
const ENDING: usize = 6;

/// Is what the list is sorted by.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum Sort {
    #[default]
    Name,
    /// Has the nearest first.
    Distance,
}

/// Has the objects in the order of the list.
#[derive(Debug, Default, Resource)]
pub(crate) struct Catalog {
    /// Has every object that matches the search, with its distance in meters.
    order: Vec<(usize, f32)>,
    /// Counts the changed objects, which are at the top.
    changed: usize,
    sort: Sort,
    search: String,
    /// Is how all objects differed from the map when the list was made.
    looks: Vec<Looks>,
    /// Is where the camera was then, and when that was.
    eye: Vec3,
    sorted: Duration,
    /// Is set when the user asked for something else, which can't wait.
    is_stale: bool,
}

/// Says how an object differs from the map.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Looks {
    is_shown: bool,
    is_changed: bool,
}

/// Is what the order depends on.
#[derive(Debug)]
struct Listed {
    object: usize,
    /// Is in lower case, without its number.
    name: String,
    number: u64,
    away: f32,
    is_changed: bool,
}

impl Catalog {
    pub(crate) fn search(&self) -> &str {
        &self.search
    }

    /// Lists only objects whose name contains a text.
    pub(crate) fn find(&mut self, search: String) {
        self.search = search;
        self.is_stale = true;
    }

    pub(crate) fn sort(&mut self, sort: Sort) {
        self.sort = sort;
        self.is_stale = true;
    }

    /// Returns what is some rows from an object, or the first one when nothing is picked.
    pub(crate) fn from(&self, last: Option<usize>, by: i32) -> Option<usize> {
        let end = self.order.len().checked_sub(1)?;
        let to = last.and_then(|last| self.at(last));
        let to = to.map_or(0, |at| at.saturating_add_signed(by as isize));
        Some(self.order[to.min(end)].0)
    }

    fn at(&self, object: usize) -> Option<usize> {
        self.order.iter().position(|(other, _)| *other == object)
    }

    /// Returns the row of an object, which counts the titles above it.
    fn row(&self, object: usize) -> Option<usize> {
        let at = self.at(object)?;
        Some(match self.changed {
            0 => at,
            changed => at + 1 + usize::from(at >= changed),
        })
    }

    /// Puts objects in order.
    fn arrange(&mut self, mut objects: Vec<Listed>) {
        objects.sort_by(|a, b| {
            let names = || (&a.name, a.number).cmp(&(&b.name, b.number));
            let order = match self.sort {
                Sort::Name => names(),
                Sort::Distance => a.away.total_cmp(&b.away),
            };
            b.is_changed.cmp(&a.is_changed).then(order)
        });
        self.changed = objects.iter().filter(|listed| listed.is_changed).count();
        let order = objects.iter().map(|listed| (listed.object, listed.away));
        self.order = order.collect();
        self.is_stale = false;
    }
}

/// Splits the number off a name, so that 10 comes after 9.
fn split(name: &str) -> (String, u64) {
    let name = name.to_lowercase();
    let parts = name.rsplit_once(' ').and_then(|(name, number)| {
        let number = number.trim_matches(['(', ')']).parse().ok()?;
        Some((name.to_owned(), number))
    });
    parts.unwrap_or((name, 0))
}

/// Shortens a long name in the middle, because its number at the end tells it apart.
fn short(name: &str) -> String {
    let letters: Vec<char> = name.chars().collect();
    if letters.len() <= LONGEST {
        return name.to_owned();
    }
    let end = letters.len() - ENDING;
    let (begin, end) = (&letters[..LONGEST - ENDING - 1], &letters[end..]);
    begin.iter().chain(['…'].iter()).chain(end).collect()
}

/// Lists what the user searches.
pub(super) fn search(
    mut asked: MessageReader<Search>,
    inspector: Res<Inspector>,
    mut catalog: ResMut<Catalog>,
) {
    if let Some(Search(text)) = asked.read().last()
        && inspector.is_open
    {
        catalog.find(text.trim().to_lowercase());
    }
}

/// Puts all objects in order again, which waits a while when only the camera moved.
pub(super) fn arrange(
    inspector: Res<Inspector>,
    objects: Res<Objects>,
    camera: Single<&GlobalTransform, With<View>>,
    time: Res<Time<Real>>,
    mut catalog: ResMut<Catalog>,
) {
    if !inspector.is_open {
        return;
    }
    let eye = camera.translation();
    let looks = (0..objects.all().len()).map(|object| Looks {
        is_shown: objects.is_shown(object),
        is_changed: objects.differs(object),
    });
    let looks: Option<Vec<_>> = objects.is_changed().then(|| looks.collect());
    let is_other = looks.as_ref().is_some_and(|looks| *looks != catalog.looks);
    let is_late = time.elapsed().saturating_sub(catalog.sorted) >= CALM;
    if !catalog.is_stale && !is_other && !(is_late && eye != catalog.eye) {
        return;
    }
    let listed = objects.all().iter().enumerate();
    let listed = listed.filter_map(|(object, known)| {
        // The others were taken apart, or are broken.
        let space = objects.space(object)?;
        let is_found = known.known.name.to_lowercase().contains(&catalog.search);
        let (name, number) = split(&known.known.name);
        is_found.then(|| Listed {
            object,
            name,
            number,
            away: space.translation.distance(eye),
            is_changed: objects.differs(object),
        })
    });
    let listed = listed.collect();
    let catalog = &mut *catalog;
    catalog.arrange(listed);
    (catalog.eye, catalog.sorted) = (eye, time.elapsed());
    if let Some(looks) = looks {
        catalog.looks = looks;
    }
}

/// Fills the rows, and scrolls to an object that was picked.
pub(super) fn show(
    front: NonSend<Front>,
    inspector: Res<Inspector>,
    objects: Res<Objects>,
    reading: Res<Reading>,
    catalog: Res<Catalog>,
    mut last: Local<Option<usize>>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    let Some(window) = front.window().filter(|_| inspector.is_open) else {
        return;
    };
    let show = window.global::<Show>();
    if reading.is_changed() || inspector.is_changed() {
        show.set_objects_problem(match reading.problem() {
            "" if reading.is_going_on() => "The map is still being read.".into(),
            "" => "".into(),
            problem => format!("There is no map. {problem}.").into(),
        });
    }
    if !catalog.is_changed() && !inspector.is_changed() {
        return;
    }
    let picked = inspector.picked();
    let row = |&(object, away): &(usize, f32)| {
        let is_drawn = objects.is_drawn(object);
        let is_here = is_drawn && objects.is_shown(object);
        let known = objects.get(object);
        Row {
            number: object as i32,
            name: known
                .map(|known| short(&known.known.name))
                .unwrap_or_default()
                .into(),
            note: match is_here {
                true => format!("{away:.0} m").into(),
                false if is_drawn => "hidden".into(),
                false => known
                    .map(collider)
                    .unwrap_or_default()
                    .to_lowercase()
                    .into(),
            },
            is_you: false,
            is_here,
            is_picked: picked == Some(object),
        }
    };
    let title = |count: usize, what: &str| {
        (catalog.changed > 0 && count > 0).then(|| Row {
            number: TITLE,
            name: format!("{count} {what}").into(),
            ..default()
        })
    };
    let (changed, others) = catalog.order.split_at(catalog.changed);
    let rows = title(changed.len(), "changed").into_iter();
    let rows = rows.chain(changed.iter().map(row));
    let rows = rows.chain(title(others.len(), "as in the game"));
    let rows = rows.chain(others.iter().map(row)).collect();
    fill(&show.get_objects(), rows, &mut redraw);
    let count = catalog.order.len();
    if catalog.search.is_empty() {
        show.set_objects_count(count as i32);
    }
    show.set_objects_order(catalog.sort as i32);
    show.set_objects_found(match (catalog.search.is_empty(), count) {
        (true, 1) => "1 object".into(),
        (true, _) => format!("{count} objects").into(),
        (false, _) => format!("{count} found").into(),
    });
    if std::mem::replace(&mut *last, picked) != picked
        && let Some(row) = picked.and_then(|picked| catalog.row(picked))
    {
        window.invoke_show_object(row as i32);
    }
}

/// Writes a number with at most two digits after the point.
fn written(number: f32) -> SharedString {
    // This also turns -0 into 0.
    let number = (f64::from(number) * 100.0).round() / 100.0 + 0.0;
    number.to_string().into()
}

/// Names what others bump into of an object, or what notices them, if it has either.
fn collider(object: &lycan_render::Object) -> &'static str {
    let obstacles = &object.known.obstacles;
    match obstacles.iter().all(|obstacle| obstacle.is_trigger) {
        _ if obstacles.is_empty() => "",
        true => "Trigger zone",
        false => "Collider",
    }
}

/// Says what a change of an object does in the running game.
fn describe(reach: Reach) -> &'static str {
    match reach {
        Reach::Game => "The running game changes too, until you close lycan.",
        Reach::Visible => "The running game changes too, but it can't hide this.",
        Reach::Soon => {
            "The running game changes too, but needs a few seconds to take this landscape apart first."
        }
        Reach::Taken => {
            "Only this view changes, because the game takes changes from another window of lycan."
        }
        Reach::NoGame => "Only this view changes.",
        Reach::NoHooks => {
            "Only this view changes. For the game too, restart it while lycan is open."
        }
        Reach::Part => {
            "Only this view changes, because the game has this in one piece with others."
        }
    }
}

/// Tells about the picked object.
pub(super) fn show_picked(
    front: NonSend<Front>,
    inspector: Res<Inspector>,
    objects: Res<Objects>,
    remote: Res<Remote>,
    camera: Single<Ref<GlobalTransform>, With<View>>,
) {
    let is_other = inspector.is_changed() || remote.is_changed();
    let is_new = is_other || objects.is_changed() || camera.is_changed();
    let Some(window) = front.window().filter(|_| is_new) else {
        return;
    };
    let show = window.global::<Show>();
    let picked = inspector.picked();
    let picked = picked.and_then(|picked| {
        let place = objects.place(picked)?;
        Some((picked, objects.get(picked)?, objects.space(picked)?, place))
    });
    show.set_has_object(picked.is_some());
    if let Some((number, object, space, place)) = picked {
        let away = space.translation.distance(camera.translation());
        let angles = angles(place.rotation);
        let reach = remote.reach(object);
        let has_collider = (object.known.ids.as_ref()).is_some_and(|ids| !ids.colliders.is_empty());
        let is_reached = matches!(reach, Reach::Game | Reach::Visible | Reach::Soon);
        let can_pass = has_collider && is_reached;
        show.set_object(Object {
            name: object.known.name.as_str().into(),
            within: object.known.within.replace('/', " / ").into(),
            distance: format!("{away:.0} m from the camera").into(),
            number: number as i32,
            x: written(place.translation.x),
            y: written(place.translation.y),
            z: written(place.translation.z),
            pitch: written(angles.x),
            yaw: written(angles.y),
            roll: written(angles.z),
            size: written(size(&place)),
            is_changed: objects.differs(number),
            is_drawn: objects.is_drawn(number),
            collider: collider(object).into(),
            can_pass,
            reach: describe(reach).into(),
        });
        // Without the game it says what the game has, and not what it would get.
        show.set_has_collision(has_collider && !(can_pass && objects.is_passable(number)));
        show.set_shows_collider(objects.is_outlined(number));
        show.set_shows_object(objects.is_visible(number));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lists objects with a name, a distance and whether they are changed.
    fn catalog(sort: Sort, objects: &[(&str, f32, bool)]) -> Catalog {
        let mut catalog = Catalog { sort, ..default() };
        let objects = objects.iter().enumerate();
        let objects = objects.map(|(object, (name, away, is_changed))| {
            let (name, number) = split(name);
            Listed {
                object,
                name,
                number,
                away: *away,
                is_changed: *is_changed,
            }
        });
        catalog.arrange(objects.collect());
        catalog
    }

    const OBJECTS: [(&str, f32, bool); 4] = [
        ("Moss (10)", 1.0, false),
        ("moss (9)", 2.0, false),
        ("tulip_1", 3.0, true),
        ("bottle", 4.0, false),
    ];

    #[test]
    fn changed_objects_are_at_the_top() {
        let order = |sort| {
            let catalog = catalog(sort, &OBJECTS);
            catalog.order.iter().map(|(object, _)| *object).collect()
        };
        let names: Vec<usize> = order(Sort::Name);
        assert_eq!(names, [2, 3, 1, 0]);
        let distances: Vec<usize> = order(Sort::Distance);
        assert_eq!(distances, [2, 0, 1, 3]);
    }

    #[test]
    fn long_names_keep_their_number() {
        assert_eq!(short("moss (9)"), "moss (9)");
        let name = short("rock_set_large_small_lp_defaultmaterial 12");
        assert_eq!(name, "rock_set_large_small_…ial 12");
        assert_eq!(name.chars().count(), LONGEST);
    }

    #[test]
    fn numbers_are_short() {
        let texts = [6197.384, -0.001, 1.5, -90.0].map(written);
        assert_eq!(texts, ["6197.38", "0", "1.5", "-90"]);
    }

    #[test]
    fn arrow_keys_skip_titles_and_stop_at_the_ends() {
        let catalog = catalog(Sort::Name, &OBJECTS);
        assert_eq!(catalog.from(None, 1), Some(2));
        assert_eq!(catalog.from(Some(2), 1), Some(3));
        assert_eq!(catalog.from(Some(0), 5), Some(0));
        assert_eq!(catalog.from(Some(2), -1), Some(2));
        // There is a title above each of these two.
        assert_eq!([2, 3].map(|object| catalog.row(object)), [Some(1), Some(3)]);
        assert_eq!(Catalog::default().from(None, 1), None);
    }
}
