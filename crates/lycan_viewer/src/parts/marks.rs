//! Marks everyone in the view at every distance, with names where there is room.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::window::RequestRedraw;
use lycan_recording::PlayerId;
use lycan_window::{MainWindow, Mark as Shown, Show, Symbol};
use slint::{ComponentHandle, Model};

use super::{Front, fill};
use crate::camera::{Click, Followed, Move};
use crate::figures::{HEIGHT, RADIUS};
use crate::people::{Chosen, Crowd, Selection};
use crate::recording::Opened;
use crate::settings::{Settings, Viewpoint};
use crate::view::View;

/// Is the height of a mark, and the size of a dot with the room around it.
const SIZE: f32 = 24.0;
/// Is the least room between two dots, below which they become a number.
const APART: f32 = 8.0;
/// Is from how many pixels on a figure is large enough to get a name.
const TALL: f32 = 24.0;
/// Is how many pixels someone has to move beyond a limit before their mark changes back.
///
/// It would flicker otherwise while they sway around the limit.
const SWAY: f32 = 8.0;
/// Is the room beside a name, so that it doesn't touch the edge.
const EDGE: f32 = 8.0;
/// Is the room for how many more people are at the same place.
const MORE: f32 = 26.0;
/// Is how near a click has to be to someone far away, in pixels.
const REACH: f32 = 8.0;

/// Is a mark on the view.
#[derive(Clone, Debug, PartialEq)]
struct Mark {
    /// Is the place on the view in pixels.
    area: Rect,
    symbol: Symbol,
    text: String,
    /// Is set when the text is on the left, because the right has no room.
    is_left: bool,
    /// Has everyone whom this stands for, the one who gave the name first.
    people: Vec<PlayerId>,
}

/// Is someone who is in the view.
#[derive(Clone, Copy, Debug)]
struct Seen {
    player: PlayerId,
    /// Is above their head in pixels.
    head: Vec2,
    /// Is the height of the figure in pixels.
    height: f32,
}

/// Is where the mouse is on the view, unless it drags something.
#[derive(Debug, Default, Resource)]
pub(crate) struct Mouse(pub(crate) Option<Vec2>);

/// Has the marks that are shown, the topmost last.
#[derive(Debug, Default, Resource)]
pub(crate) struct Marks(Vec<Mark>);

/// Returns the index of the mark that a window shows at a place, which spares asking the world.
pub(crate) fn find(window: &MainWindow, place: Vec2) -> Option<usize> {
    let marks = window.global::<Show>().get_marks();
    marks.iter().position(|mark| {
        let area = Rect::new(mark.x, mark.y, mark.x + mark.width, mark.y + SIZE);
        mark.is_visible && area.contains(place)
    })
}

/// Returns whether someone had their own name on these marks.
fn is_named(marks: &[Mark], player: PlayerId) -> bool {
    let mark = marks.iter().find(|mark| mark.people[0] == player);
    mark.is_some_and(|mark| mark.symbol != Symbol::Group && !mark.text.is_empty())
}

/// Returns marks that don't cover each other. `picked` has whom to always name, the first first.
///
/// `before` has the last marks, which stay as they are where they can. `wide` tells how wide a text
/// is in pixels.
fn arrange<'a>(
    size: Vec2,
    seen: &[Seen],
    picked: &[PlayerId],
    before: &[Mark],
    name: impl Fn(PlayerId) -> &'a str,
    mut wide: impl FnMut(&str) -> f32,
) -> Vec<Mark> {
    let mut marks: Vec<Mark> = Vec::new();
    let is_free = |marks: &[Mark], area: Rect| {
        marks
            .iter()
            .all(|mark| mark.area.intersect(area).is_empty())
    };
    let box_at =
        |head: Vec2| Rect::from_center_size(head - Vec2::Y * SIZE / 2.0, Vec2::splat(SIZE));
    for player in picked {
        let Some(seen) = seen.iter().find(|seen| seen.player == *player) else {
            continue;
        };
        let dot = box_at(seen.head);
        let long = wide(name(*player)) + EDGE + MORE;
        let is_left = dot.max.x + long > size.x && dot.min.x > long;
        let mut area = dot;
        match is_left {
            true => area.min.x -= long,
            false => area.max.x += long,
        }
        // People at the same place are listed below each other.
        while !is_free(&marks, area) && area.max.y < size.y {
            (area.min.y, area.max.y) = (area.min.y + SIZE, area.max.y + SIZE);
        }
        marks.push(Mark {
            area,
            symbol: match *player {
                PlayerId::YOU => Symbol::You,
                _ => Symbol::Picked,
            },
            text: name(*player).to_owned(),
            is_left,
            people: vec![*player],
        });
    }
    let others = || seen.iter().filter(|seen| !picked.contains(&seen.player));
    // Whoever has a name keeps it, also when someone else becomes a little larger.
    let near = others().map(|seen| (is_named(before, seen.player), seen));
    let is_tall = |is_old: bool, seen: &Seen| seen.height >= TALL - if is_old { SWAY } else { 0.0 };
    let mut near: Vec<(bool, &Seen)> = near
        .filter(|(is_old, seen)| is_tall(*is_old, seen))
        .collect();
    near.sort_by(|(is_old, a), (is_other_old, b)| {
        let by_height = b.height.total_cmp(&a.height);
        is_other_old.cmp(is_old).then(by_height)
    });
    let mut named = Vec::new();
    for (is_old, seen) in near {
        let long = wide(name(seen.player)) + 2.0 * EDGE + MORE;
        let area = Rect::from_center_size(seen.head - Vec2::Y * SIZE / 2.0, vec2(long, SIZE));
        let sway = if is_old { 0.0 } else { SWAY };
        if is_free(&marks, area.inflate(sway)) {
            named.push(seen.player);
            marks.push(Mark {
                area,
                symbol: Symbol::None,
                text: name(seen.player).to_owned(),
                is_left: false,
                people: vec![seen.player],
            });
        }
    }
    for seen in others().filter(|seen| !named.contains(&seen.player)) {
        let area = box_at(seen.head);
        let is_near = |mark: &Mark, room: f32| !mark.area.intersect(area.inflate(room)).is_empty();
        let old = before
            .iter()
            .find(|mark| mark.people.contains(&seen.player));
        let stays = |mark: &Mark| {
            old.is_some_and(|old| old.people.contains(&mark.people[0]))
                && is_near(mark, APART + SWAY)
        };
        let at = marks.iter().position(stays);
        let at = at.or_else(|| marks.iter().position(|mark| is_near(mark, APART)));
        match at {
            Some(at) => marks[at].people.push(seen.player),
            None => marks.push(Mark {
                area,
                symbol: Symbol::Other,
                text: String::new(),
                is_left: false,
                people: vec![seen.player],
            }),
        }
    }
    for mark in &mut marks {
        match mark.symbol {
            Symbol::Other if mark.people.len() > 1 => {
                (mark.symbol, mark.text) = (Symbol::Group, mark.people.len().to_string());
            }
            Symbol::Other => continue,
            _ => mark.text += &mark.more(),
        }
        mark.fit(wide(&mark.text));
    }
    marks
}

/// Names everyone who stands alone, unless the name would cover another mark.
fn name_loners<'a>(
    marks: &mut [Mark],
    size: Vec2,
    before: &[Mark],
    name: impl Fn(PlayerId) -> &'a str,
    mut wide: impl FnMut(&str) -> f32,
) {
    let alone = (0..marks.len()).filter(|index| marks[*index].symbol == Symbol::Other);
    let mut alone: Vec<(bool, usize)> = alone
        .map(|index| (is_named(before, marks[index].people[0]), index))
        .collect();
    // Whoever has a name already keeps it.
    alone.sort_by_key(|(is_old, _)| !is_old);
    for (is_old, index) in alone {
        let mut named = marks[index].clone();
        named.name(name(named.people[0]), size, &mut wide);
        let mut others = marks.iter().enumerate().filter(|(at, _)| *at != index);
        let area = named.area.inflate(if is_old { 0.0 } else { SWAY });
        if others.all(|(_, other)| other.area.intersect(area).is_empty()) {
            marks[index] = named;
        }
    }
}

impl Mark {
    /// Returns whether this stands for several people of whom none matters more.
    fn is_group(&self) -> bool {
        matches!(self.symbol, Symbol::Other | Symbol::Group) && self.people.len() > 1
    }

    /// Writes how many people this stands for besides the first one.
    fn more(&self) -> String {
        match self.people.len() {
            ..=1 => String::new(),
            count => format!(" +{}", count - 1),
        }
    }

    /// Leaves as much room as a text of some width needs, and keeps the dot where it is.
    fn fit(&mut self, long: f32) {
        let has_dot = !matches!(self.symbol, Symbol::None | Symbol::Group);
        match (has_dot, self.is_left) {
            (true, true) => self.area.min.x = self.area.max.x - SIZE - long - EDGE,
            (true, false) => self.area.max.x = self.area.min.x + SIZE + long + EDGE,
            (false, _) => {
                let half = (long / 2.0 + EDGE).max(SIZE / 2.0);
                let middle = self.area.center().x;
                (self.area.min.x, self.area.max.x) = (middle - half, middle + half);
            }
        }
    }

    /// Tells who is at a dot or a number.
    fn name(&mut self, name: &str, size: Vec2, wide: impl FnOnce(&str) -> f32) {
        self.text = name.to_owned() + &self.more();
        self.symbol = Symbol::Other;
        let long = wide(&self.text);
        self.is_left = self.area.min.x + SIZE + long + EDGE > size.x;
        self.fit(long);
    }
}

/// Puts a mark on everyone in the view.
pub(super) fn place(
    front: NonSend<Front>,
    crowd: Res<Crowd>,
    chosen: Res<Chosen>,
    opened: Option<Res<Opened>>,
    followed: Followed,
    settings: Res<Settings>,
    camera: Single<(&Camera, &GlobalTransform), With<View>>,
    mouse: Res<Mouse>,
    mut marks: ResMut<Marks>,
    mut widths: Local<HashMap<String, f32>>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    let (Some(window), Some(opened)) = (front.window(), opened) else {
        return;
    };
    let (camera, eye) = *camera;
    // Names have to stay with their figures, which only move when the view is drawn.
    let is_same = !mouse.is_changed()
        && !chosen.is_changed()
        && !opened.is_changed()
        && !settings.is_changed();
    if !camera.is_active && is_same {
        return;
    }
    let Some(size) = camera.logical_viewport_size() else {
        return;
    };
    let on_view = |place: Vec3| camera.world_to_viewport(eye, place).ok();
    let eyes = followed.eyes();
    let has_names = settings.has_people && settings.has_names;
    let people = crowd.people().iter().filter(|_| has_names);
    let seen = people.filter(|someone| Some(someone.player) != eyes);
    let seen = seen.filter_map(|someone| {
        let head = on_view(someone.place + Vec3::Y * HEIGHT)?;
        let is_inside = Rect::from_corners(Vec2::ZERO, size).contains(head);
        is_inside.then(|| Seen {
            player: someone.player,
            head,
            height: on_view(someone.place).map_or(0.0, |feet| feet.distance(head)),
        })
    });
    let seen: Vec<Seen> = seen.collect();
    let mut picked: Vec<PlayerId> = chosen.last().into_iter().collect();
    let others = chosen
        .players()
        .filter(|player| Some(*player) != chosen.last());
    picked.extend(others);
    if !picked.contains(&PlayerId::YOU) {
        picked.push(PlayerId::YOU);
    }
    let name = |player: PlayerId| match player {
        PlayerId::YOU => "You",
        _ => opened.name(player),
    };
    let mut wide = |text: &str| match widths.get(text) {
        Some(width) => *width,
        None => {
            window.set_measured(text.into());
            let width = window.get_measured_width();
            widths.insert(text.to_owned(), width);
            width
        }
    };
    let mut list = arrange(size, &seen, &picked, &marks.0, name, &mut wide);
    name_loners(&mut list, size, &marks.0, name, &mut wide);
    let below = mouse.0.and_then(|mouse| {
        let at = list.iter().position(|mark| mark.area.contains(mouse))?;
        let mut mark = list.remove(at);
        if mark.symbol == Symbol::Group || mark.text.is_empty() {
            mark.name(name(mark.people[0]), size, &mut wide);
        }
        // Whatever the mouse points at is above everything else.
        list.push(mark);
        Some(list.len() - 1)
    });
    let shown = list.iter().enumerate().map(|(index, mark)| Shown {
        x: mark.area.min.x.round(),
        y: mark.area.min.y.round(),
        width: mark.area.width().ceil(),
        symbol: mark.symbol,
        text: mark.text.as_str().into(),
        is_left: mark.is_left,
        is_hovered: below == Some(index),
        is_visible: true,
    });
    let mut shown: Vec<Shown> = shown.collect();
    let show = window.global::<Show>();
    let model = show.get_marks();
    // Marks that nobody needs stay hidden, because creating them again takes a frame.
    let count = model.row_count().max(shown.len());
    shown.resize_with(count, Shown::default);
    fill(&model, shown, &mut redraw);
    show.set_has_mark_below(below.is_some());
    marks.0 = list;
}

/// Chooses whoever was clicked, by their mark or their figure, or goes closer.
pub(super) fn click(
    mut clicks: MessageReader<Click>,
    camera: Single<(&Camera, &GlobalTransform), With<View>>,
    crowd: Res<Crowd>,
    marks: Res<Marks>,
    mut settings: ResMut<Settings>,
    mut chosen: ResMut<Chosen>,
    mut moves: MessageWriter<Move>,
) {
    let (camera, eye) = *camera;
    let on_view = |place: Vec3| camera.world_to_viewport_with_depth(eye, place).ok();
    for click in clicks.read() {
        let mut marks = marks.0.iter().rev();
        let mark = marks.find(|mark| mark.area.contains(click.place));
        let figure = || {
            let clicked = crowd.people().iter().filter_map(|someone| {
                let feet = on_view(someone.place)?;
                let head = on_view(someone.place + Vec3::Y * HEIGHT)?;
                let radius = (head.xy().distance(feet.xy()) * RADIUS / HEIGHT).max(REACH);
                let body = Segment2d::new(feet.xy(), head.xy());
                let is_hit = body.closest_point(click.place).distance(click.place) <= radius;
                is_hit.then_some((someone.player, feet.z))
            });
            let nearest = clicked.min_by(|(_, a), (_, b)| a.total_cmp(b));
            nearest.map(|(player, _)| player)
        };
        if let Some(group) = mark.filter(|mark| mark.is_group()) {
            let places = group.people.iter().filter_map(|player| crowd.find(*player));
            let places: Vec<Vec3> = places.map(|someone| someone.place).collect();
            if !places.is_empty() {
                let middle = places.iter().sum::<Vec3>() / places.len() as f32;
                moves.write(Move::Closer(middle));
            }
            continue;
        }
        let figure = || settings.has_people.then(figure).flatten();
        let player = mark.map(|mark| mark.people[0]).or_else(figure);
        match (player, click.again) {
            (Some(player), None) => {
                let selection = match click.adds {
                    true => Selection::Toggle,
                    false => Selection::Replace,
                };
                chosen.click(player, selection, &mut settings);
            }
            (Some(player), Some(_)) => {
                chosen.add(player);
                settings.viewpoint = Viewpoint::Follow;
            }
            (None, Some(below)) => drop(moves.write(Move::Closer(below))),
            (None, None) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIEW: Vec2 = Vec2::new(800.0, 600.0);

    fn wide(text: &str) -> f32 {
        text.chars().count() as f32 * 7.0
    }

    /// Returns 60 people in rows, of whom the first ones are near.
    fn crowd() -> Vec<Seen> {
        (0..60)
            .map(|player: u16| Seen {
                player: player.into(),
                head: vec2(
                    f32::from(player % 12) * 31.0 + 40.0,
                    f32::from(player / 12) * 17.0 + 60.0,
                ),
                height: if player < 20 { 60.0 } else { 5.0 },
            })
            .collect()
    }

    #[test]
    fn marks_never_cover_each_other_and_stand_for_everyone_once() {
        let names: Vec<String> = (0..60).map(|player| format!("Player {player}")).collect();
        let name = |player| names[PlayerId::index(player)].as_str();
        let marks = arrange(
            VIEW,
            &crowd(),
            &[5, 17, 0].map(PlayerId::from),
            &[],
            name,
            wide,
        );
        for (index, mark) in marks.iter().enumerate() {
            for other in &marks[..index] {
                assert!(
                    mark.area.intersect(other.area).is_empty(),
                    "{mark:?} covers {other:?}"
                );
            }
        }
        let people = marks.iter().flat_map(|mark| &mark.people);
        let mut people: Vec<usize> = people.map(|player| player.index()).collect();
        people.sort_unstable();
        assert_eq!(people, (0..60).collect::<Vec<_>>());
    }

    #[test]
    fn picked_people_and_you_always_have_a_name() {
        let same = |player: u16| Seen {
            player: player.into(),
            head: vec2(790.0, 60.0),
            height: 5.0,
        };
        let seen: Vec<Seen> = (0..9).map(same).collect();
        let picked = [4.into(), 7.into(), PlayerId::YOU];
        let marks = arrange(VIEW, &seen, &picked, &[], |_| "someone", wide);
        let named = marks.iter().filter(|mark| mark.text.starts_with("someone"));
        let named: Vec<PlayerId> = named.map(|mark| mark.people[0]).collect();
        assert_eq!(named, picked);
        assert!(
            marks.iter().all(|mark| mark.is_left),
            "there is no room on the right"
        );
    }

    #[test]
    fn someone_alone_has_a_name_unless_it_covers_another_mark() {
        let at = |player: u16, x| Seen {
            player: player.into(),
            head: vec2(x, 100.0),
            height: 5.0,
        };
        let seen = [at(1, 50.0), at(2, 90.0), at(3, 200.0)];
        let mut marks = arrange(VIEW, &seen, &[], &[], |_| "Anna", wide);
        name_loners(&mut marks, VIEW, &[], |_| "Anna", wide);
        let texts: Vec<&str> = marks.iter().map(|mark| &*mark.text).collect();
        assert_eq!(texts, ["", "Anna", "Anna"]);
    }

    #[test]
    fn far_people_apart_are_dots_and_together_a_number() {
        let at = |player: u16, x| Seen {
            player: player.into(),
            head: vec2(x, 100.0),
            height: 5.0,
        };
        let seen = [at(1, 50.0), at(2, 80.0), at(3, 200.0)];
        let marks = arrange(VIEW, &seen, &[], &[], |_| "x", wide);
        let marks: Vec<_> = marks
            .iter()
            .map(|mark| (mark.symbol, &*mark.text))
            .collect();
        assert_eq!(marks, [(Symbol::Group, "2"), (Symbol::Other, "")]);
    }

    #[test]
    fn a_dot_stays_in_place_when_its_name_appears() {
        for x in [100.0, 780.0] {
            let seen = [Seen {
                player: 1.into(),
                head: vec2(x, 100.0),
                height: 5.0,
            }];
            let mut marks = arrange(VIEW, &seen, &[], &[], |_| "", wide);
            let dot = marks[0].area;
            marks[0].name("Anna", VIEW, wide);
            let named = marks[0].area;
            let corner = if marks[0].is_left {
                named.max
            } else {
                named.min
            };
            let old = if marks[0].is_left { dot.max } else { dot.min };
            assert_eq!((corner, &*marks[0].text), (old, "Anna"));
            assert!(named.width() > dot.width() && named.max.x <= VIEW.x);
        }
    }

    #[test]
    fn swaying_around_a_limit_changes_no_mark() {
        let far = |player: u16, x| Seen {
            player: player.into(),
            head: vec2(x, 100.0),
            height: 5.0,
        };
        let tall = |player: u16, height| Seen {
            player: player.into(),
            head: vec2(300.0 + f32::from(player), 300.0),
            height,
        };
        let marks_at = |sway: f32, before: &[Mark]| {
            let seen = [
                // These two are a number while they are close to each other.
                far(1, 50.0),
                far(2, 81.0 + sway),
                // The name of the first one ends where the second one starts.
                far(3, 200.0),
                far(4, 260.0 + sway),
                // Whoever is larger gets the name, if they are large enough.
                tall(5, TALL + 0.5 + sway),
                tall(6, TALL + 0.5 - sway),
            ];
            let mut marks = arrange(VIEW, &seen, &[], before, |_| "Anna", wide);
            name_loners(&mut marks, VIEW, before, |_| "Anna", wide);
            marks
        };
        let shown = |marks: &[Mark]| {
            let mut shown: Vec<_> = marks
                .iter()
                .map(|mark| (mark.people.clone(), mark.text.clone()))
                .collect();
            shown.sort();
            shown
        };
        let first = marks_at(-1.0, &[]);
        assert_ne!(shown(&first), shown(&marks_at(1.0, &[])));
        let mut marks = first.clone();
        for step in 0..10 {
            marks = marks_at(if step % 2 == 0 { 1.0 } else { -1.0 }, &marks);
            assert_eq!(shown(&marks), shown(&first), "after step {step}");
        }
    }
}
