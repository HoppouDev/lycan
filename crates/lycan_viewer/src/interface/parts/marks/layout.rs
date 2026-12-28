//! Decides which marks there is room for, and who gets a name.

use bevy::prelude::*;
use lycan_recording::PlayerId;
use lycan_window::Symbol;

/// Is the height of a mark, and the size of a dot with the room around it.
pub(super) const SIZE: f32 = 24.0;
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
/// Is a mark on the view.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Mark {
    /// Is the place on the view in pixels.
    pub(super) area: Rect,
    pub(super) symbol: Symbol,
    pub(super) text: String,
    /// Is set when the text is on the left, because the right has no room.
    pub(super) is_left: bool,
    /// Has everyone whom this stands for, the one who gave the name first.
    pub(super) people: Vec<PlayerId>,
}

/// Is someone who is in the view.
#[derive(Clone, Copy, Debug)]
pub(super) struct Seen {
    pub(super) player: PlayerId,
    /// Is above their head in pixels.
    pub(super) head: Vec2,
    /// Is the height of the figure in pixels.
    pub(super) height: f32,
}

/// Returns whether someone had their own name on these marks.
fn is_named(marks: &[Mark], player: PlayerId) -> bool {
    let mark = marks.iter().find(|mark| mark.people[0] == player);
    mark.is_some_and(|mark| mark.symbol != Symbol::Group && !mark.text.is_empty())
}

/// Returns the room of a dot above someone's head.
fn dot(head: Vec2) -> Rect {
    Rect::from_center_size(head - Vec2::Y * SIZE / 2.0, Vec2::splat(SIZE))
}

/// Returns whether no mark is in an area.
fn is_free(marks: &[Mark], area: Rect) -> bool {
    marks
        .iter()
        .all(|mark| mark.area.intersect(area).is_empty())
}

/// Returns marks that don't cover each other. `picked` has whom to always name, the first first.
///
/// `before` has the last marks, which stay as they are where they can.
/// `wide` tells how wide a text is in pixels.
pub(super) fn arrange<'a>(
    size: Vec2,
    seen: &[Seen],
    picked: &[PlayerId],
    before: &[Mark],
    name: impl Fn(PlayerId) -> &'a str,
    mut wide: impl FnMut(&str) -> f32,
) -> Vec<Mark> {
    let mut marks = Vec::new();
    for player in picked {
        if let Some(seen) = seen.iter().find(|seen| seen.player == *player) {
            let text = name(*player);
            let long = wide(text) + EDGE + MORE;
            let mark = name_picked(&marks, size, seen, text, long);
            marks.push(mark);
        }
    }
    let others = seen.iter().filter(|seen| !picked.contains(&seen.player));
    let others: Vec<&Seen> = others.collect();
    name_near(&mut marks, &others, before, name, &mut wide);
    let named: Vec<PlayerId> = marks.iter().map(|mark| mark.people[0]).collect();
    for seen in others.iter().filter(|seen| !named.contains(&seen.player)) {
        add_far(&mut marks, seen, before);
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

/// Returns the mark of someone who always has a name, which needs `long` pixels.
fn name_picked(marks: &[Mark], size: Vec2, seen: &Seen, name: &str, long: f32) -> Mark {
    let dot = dot(seen.head);
    let is_left = dot.max.x + long > size.x && dot.min.x > long;
    let mut area = dot;
    match is_left {
        true => area.min.x -= long,
        false => area.max.x += long,
    }
    // People at the same place are listed below each other.
    while !is_free(marks, area) && area.max.y < size.y {
        (area.min.y, area.max.y) = (area.min.y + SIZE, area.max.y + SIZE);
    }
    Mark {
        area,
        symbol: match seen.player {
            PlayerId::YOU => Symbol::You,
            _ => Symbol::Picked,
        },
        text: name.to_owned(),
        is_left,
        people: vec![seen.player],
    }
}

/// Names large figures where there is room, the largest first.
fn name_near<'a>(
    marks: &mut Vec<Mark>,
    seen: &[&Seen],
    before: &[Mark],
    name: impl Fn(PlayerId) -> &'a str,
    mut wide: impl FnMut(&str) -> f32,
) {
    // Whoever has a name keeps it, also when someone else becomes a little larger.
    let near = seen
        .iter()
        .map(|seen| (is_named(before, seen.player), *seen));
    let is_tall = |is_old: bool, seen: &Seen| seen.height >= TALL - if is_old { SWAY } else { 0.0 };
    let mut near: Vec<(bool, &Seen)> = near
        .filter(|(is_old, seen)| is_tall(*is_old, seen))
        .collect();
    near.sort_by(|(is_old, a), (is_other_old, b)| {
        let by_height = b.height.total_cmp(&a.height);
        is_other_old.cmp(is_old).then(by_height)
    });
    for (is_old, seen) in near {
        let text = name(seen.player);
        let long = wide(text) + 2.0 * EDGE + MORE;
        let area = Rect::from_center_size(seen.head - Vec2::Y * SIZE / 2.0, vec2(long, SIZE));
        let sway = if is_old { 0.0 } else { SWAY };
        if is_free(marks, area.inflate(sway)) {
            marks.push(Mark {
                area,
                symbol: Symbol::None,
                text: text.to_owned(),
                is_left: false,
                people: vec![seen.player],
            });
        }
    }
}

/// Adds a dot for someone, or counts them at a mark that is too near for one.
fn add_far(marks: &mut Vec<Mark>, seen: &Seen, before: &[Mark]) {
    let area = dot(seen.head);
    let is_near = |mark: &Mark, room: f32| !mark.area.intersect(area.inflate(room)).is_empty();
    let old = before
        .iter()
        .find(|mark| mark.people.contains(&seen.player));
    let stays = |mark: &Mark| {
        old.is_some_and(|old| old.people.contains(&mark.people[0])) && is_near(mark, APART + SWAY)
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

/// Names everyone who stands alone, unless the name would cover another mark.
pub(super) fn name_loners<'a>(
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
    pub(super) fn is_group(&self) -> bool {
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
    pub(super) fn name(&mut self, name: &str, size: Vec2, wide: impl FnOnce(&str) -> f32) {
        self.text = name.to_owned() + &self.more();
        self.symbol = Symbol::Other;
        let long = wide(&self.text);
        self.is_left = self.area.min.x + SIZE + long + EDGE > size.x;
        self.fit(long);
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
