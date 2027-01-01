//! Decides which marks there is room for, and who gets a name.

use bevy::prelude::*;
use lycan_recording::PlayerId;
use lycan_window::Symbol;

/// Is the height of a name, and the size of a dot with the room around it.
const SIZE: f32 = 24.0;
/// Is the room for an arrow below a name.
const ARROW: f32 = 10.0;
/// Is the room for a dot below a name, which is where it was without one.
const DOT: f32 = 18.0;
/// Is from how many pixels on a figure is large enough to get a name.
const TALL: f32 = 24.0;
/// Is how many pixels someone has to move beyond a limit before their mark changes back.
///
/// It would flicker otherwise while they sway around the limit.
const SWAY: f32 = 8.0;
/// Is the room beside a name, which its shadow needs.
const EDGE: f32 = 8.0;
/// Is a mark on the view.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Mark {
    /// Is the place on the view in pixels.
    pub(super) area: Rect,
    /// Is how far from the left of the view the head is, which has the arrow or the dot above it.
    pub(super) head: f32,
    pub(super) symbol: Symbol,
    pub(super) text: String,
    pub(super) player: PlayerId,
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
    let mark = marks.iter().find(|mark| mark.player == player);
    mark.is_some_and(|mark| !mark.text.is_empty())
}

/// Returns whether no mark is in an area.
fn is_free(marks: &[Mark], area: Rect) -> bool {
    marks
        .iter()
        .all(|mark| mark.area.intersect(area).is_empty())
}

/// Returns a mark for everyone. `picked` has whom to always name, and no other name covers a mark with one.
///
/// `before` has the last marks, which stay as they are where they can.
/// `wide` tells how wide a text is in pixels.
pub(super) fn arrange<'a>(
    view: Vec2,
    seen: &[Seen],
    picked: &[PlayerId],
    before: &[Mark],
    name: impl Fn(PlayerId) -> &'a str,
    mut wide: impl FnMut(&str) -> f32,
) -> Vec<Mark> {
    let mut marks = Vec::new();
    for seen in seen.iter().filter(|seen| picked.contains(&seen.player)) {
        let symbol = match seen.player {
            PlayerId::YOU => Symbol::You,
            _ => Symbol::Picked,
        };
        let mut mark = Mark::new(seen, symbol, name(seen.player));
        mark.fit(wide(&mark.text), view);
        marks.push(mark);
    }
    let others = seen.iter().filter(|seen| !picked.contains(&seen.player));
    let others: Vec<&Seen> = others.collect();
    name_near(&mut marks, view, &others, before, name, &mut wide);
    let named: Vec<PlayerId> = marks.iter().map(|mark| mark.player).collect();
    let others = others.iter().filter(|seen| !named.contains(&seen.player));
    marks.extend(others.map(|seen| Mark::new(seen, Symbol::Other, "")));
    marks
}

/// Names large figures where there is room, the largest first.
fn name_near<'a>(
    marks: &mut Vec<Mark>,
    view: Vec2,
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
        let mut mark = Mark::new(seen, Symbol::None, name(seen.player));
        mark.fit(wide(&mark.text), view);
        let sway = if is_old { 0.0 } else { SWAY };
        if is_free(marks, mark.area.inflate(sway)) {
            marks.push(mark);
        }
    }
}

/// Names everyone who stands alone, unless the name would cover another mark or move their dot.
pub(super) fn name_loners<'a>(
    marks: &mut [Mark],
    view: Vec2,
    before: &[Mark],
    name: impl Fn(PlayerId) -> &'a str,
    mut wide: impl FnMut(&str) -> f32,
) {
    let alone = (0..marks.len()).filter(|index| marks[*index].symbol == Symbol::Other);
    let mut alone: Vec<(bool, usize)> = alone
        .map(|index| (is_named(before, marks[index].player), index))
        .collect();
    // Whoever has a name already keeps it.
    alone.sort_by_key(|(is_old, _)| !is_old);
    for (is_old, index) in alone {
        let mut named = marks[index].clone();
        named.name(name(named.player), view, &mut wide);
        let mut others = marks.iter().enumerate().filter(|(at, _)| *at != index);
        let area = named.area.inflate(if is_old { 0.0 } else { SWAY });
        let has_room = named.area.max.y <= marks[index].area.max.y;
        if has_room && others.all(|(_, other)| other.area.intersect(area).is_empty()) {
            marks[index] = named;
        }
    }
}

impl Mark {
    /// Creates the mark of someone with the room of a dot above their head.
    fn new(seen: &Seen, symbol: Symbol, name: &str) -> Self {
        let middle = seen.head - Vec2::Y * SIZE / 2.0;
        Mark {
            area: Rect::from_center_size(middle, Vec2::splat(SIZE)),
            head: seen.head.x,
            symbol,
            text: name.to_owned(),
            player: seen.player,
        }
    }

    /// Leaves as much room as a text of some width needs, above what marks the head.
    ///
    /// A name moves away from the edges of the view, and only the top edge also moves the arrow or the dot.
    fn fit(&mut self, long: f32, view: Vec2) {
        // Half of it is a whole number of pixels, so that the name does not tremble when it moves.
        let wide = ((long / 2.0 + EDGE).ceil() * 2.0).max(SIZE);
        let high = SIZE
            + match self.symbol {
                Symbol::You | Symbol::Picked => ARROW,
                Symbol::Other => DOT,
                Symbol::None => 0.0,
            };
        let left = (self.head - wide / 2.0).min(view.x - wide).max(0.0);
        let bottom = self.area.max.y.max(high);
        self.area = Rect::new(left, bottom - high, left + wide, bottom);
    }

    /// Tells who is at a dot.
    pub(super) fn name(&mut self, name: &str, view: Vec2, wide: impl FnOnce(&str) -> f32) {
        name.clone_into(&mut self.text);
        self.symbol = Symbol::Other;
        self.fit(wide(&self.text), view);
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
    fn everyone_has_one_mark_and_names_never_cover_each_other() {
        let names: Vec<String> = (0..60).map(|player| format!("Player {player}")).collect();
        let name = |player| names[PlayerId::index(player)].as_str();
        let picked = [17, 8, 0].map(PlayerId::from);
        let marks = arrange(VIEW, &crowd(), &picked, &[], name, wide);
        let named: Vec<&Mark> = marks.iter().filter(|mark| !mark.text.is_empty()).collect();
        assert!(named.len() > picked.len());
        for (index, mark) in named.iter().enumerate() {
            for other in &named[..index] {
                assert!(
                    mark.area.intersect(other.area).is_empty(),
                    "{mark:?} covers {other:?}"
                );
            }
        }
        let mut people: Vec<usize> = marks.iter().map(|mark| mark.player.index()).collect();
        people.sort_unstable();
        assert_eq!(people, (0..60).collect::<Vec<_>>());
    }

    #[test]
    fn picked_people_keep_their_names_over_their_heads_at_the_same_place() {
        let same = |player: u16| Seen {
            player: player.into(),
            head: vec2(400.0, 60.0),
            height: 5.0,
        };
        let seen: Vec<Seen> = (0..9).map(same).collect();
        let picked = [PlayerId::YOU, 4.into(), 7.into()];
        let marks = arrange(VIEW, &seen, &picked, &[], |_| "someone", wide);
        assert!(marks.iter().all(|mark| mark.area.max.y == 60.0));
        let named = marks.iter().filter(|mark| mark.text == "someone");
        let named: Vec<PlayerId> = named.map(|mark| mark.player).collect();
        assert_eq!(named, picked);
    }

    #[test]
    fn names_stay_inside_of_the_view() {
        let corners = [
            Vec2::ZERO,
            vec2(VIEW.x, 0.0),
            vec2(0.0, VIEW.y),
            VIEW,
            vec2(3.0, 300.0),
        ];
        let view = Rect::from_corners(Vec2::ZERO, VIEW);
        for (head, height) in corners
            .into_iter()
            .flat_map(|head| [(head, 5.0), (head, 90.0)])
        {
            let seen = [Seen {
                player: 3.into(),
                head,
                height,
            }];
            for picked in [&[][..], &[3.into()]] {
                let mut marks = arrange(VIEW, &seen, picked, &[], |_| "someone", wide);
                if marks[0].text.is_empty() {
                    marks[0].name("someone", VIEW, wide);
                }
                let Mark { area, head, .. } = marks[0];
                assert_eq!(
                    view.union(area),
                    view,
                    "{picked:?} at {head} leaves the view"
                );
                assert!(head >= area.min.x && head <= area.max.x);
            }
        }
    }

    #[test]
    fn someone_alone_has_a_name_unless_it_covers_another_mark() {
        let at = |player: u16, x| Seen {
            player: player.into(),
            head: vec2(x, 100.0),
            height: 5.0,
        };
        let seen = [at(1, 50.0), at(2, 84.0), at(3, 200.0)];
        let mut marks = arrange(VIEW, &seen, &[], &[], |_| "Anna", wide);
        name_loners(&mut marks, VIEW, &[], |_| "Anna", wide);
        let texts: Vec<&str> = marks.iter().map(|mark| &*mark.text).collect();
        assert_eq!(texts, ["", "", "Anna"]);
    }

    #[test]
    fn a_dot_stays_in_place_when_its_name_appears() {
        for (x, y) in [(100.0, 100.0), (790.0, 100.0), (400.0, 20.0)] {
            let seen = [Seen {
                player: 1.into(),
                head: vec2(x, y),
                height: 5.0,
            }];
            let mut marks = arrange(VIEW, &seen, &[], &[], |_| "", wide);
            let dot = marks[0].clone();
            name_loners(&mut marks, VIEW, &[], |_| "Anna", wide);
            assert_eq!(
                (marks[0].head, marks[0].area.max.y),
                (dot.head, dot.area.max.y)
            );
            // A name above it would leave the view.
            assert_eq!(marks[0].text.is_empty(), y < 40.0);
        }
    }

    #[test]
    fn a_name_has_the_same_size_wherever_it_goes() {
        let size = |x: f32| {
            let seen = [Seen {
                player: 1.into(),
                head: vec2(x, 100.0),
                height: 90.0,
            }];
            let mark = arrange(VIEW, &seen, &[], &[], |_| "Anna", |_| 33.3).remove(0);
            (mark.area.width(), (mark.head - mark.area.min.x).round())
        };
        let steps = (0..1000).map(|step| size(300.0 + step as f32 * 0.137));
        let steps: Vec<_> = steps.collect();
        assert!(steps.iter().all(|one| *one == steps[0]), "{:?}", steps[0]);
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
                // The name of the first one ends where the room of the second one starts.
                far(3, 200.0),
                far(4, 234.0 + sway),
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
                .map(|mark| (mark.player, mark.text.clone()))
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
