//! Decides where names are in the view.

use bevy::prelude::*;
use lycan_recording::PlayerId;
use lycan_window::Symbol;

/// Is the height of a name.
const SIZE: f32 = 24.0;
/// Is the room for an arrow below a name.
const ARROW: f32 = 10.0;
/// Is the room beside a name, which its shadow needs.
const EDGE: f32 = 8.0;

/// Is a name on the view.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Mark {
    /// Is the place on the view in pixels.
    pub(super) area: Rect,
    /// Is how far from the left of the view the head is, which has the arrow above it.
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
    /// Is how far they are from the camera.
    pub(super) away: f32,
}

/// Returns the names of everyone over their heads, the topmost last.
///
/// Whoever is nearer is above others, and those in `picked` are above everyone.
/// `wide` tells how wide a text is in pixels.
pub(super) fn arrange<'a>(
    view: Vec2,
    mut seen: Vec<Seen>,
    picked: impl Fn(PlayerId) -> bool,
    name: impl Fn(PlayerId) -> &'a str,
    mut wide: impl FnMut(&str) -> f32,
) -> Vec<Mark> {
    seen.sort_by(|one, other| {
        let by_pick = picked(one.player).cmp(&picked(other.player));
        by_pick.then(other.away.total_cmp(&one.away))
    });
    let marks = seen.iter().map(|seen| {
        let text = name(seen.player);
        let symbol = match seen.player {
            PlayerId::YOU => Symbol::You,
            player if picked(player) => Symbol::Picked,
            _ => Symbol::None,
        };
        Mark::new(view, seen, symbol, text, wide(text))
    });
    marks.collect()
}

impl Mark {
    /// Creates the name of someone, whose text has this width.
    ///
    /// It moves away from the edges of the view, and only those at the top and the bottom also move the arrow.
    fn new(view: Vec2, seen: &Seen, symbol: Symbol, text: &str, long: f32) -> Self {
        // Half of it is a whole number of pixels, so that the name does not tremble when it moves.
        let wide = ((long / 2.0 + EDGE).ceil() * 2.0).max(SIZE);
        let high = SIZE + if symbol == Symbol::None { 0.0 } else { ARROW };
        let left = (seen.head.x - wide / 2.0).min(view.x - wide).max(0.0);
        let bottom = seen.head.y.min(view.y).max(high);
        Mark {
            area: Rect::new(left, bottom - high, left + wide, bottom),
            head: seen.head.x,
            symbol,
            text: text.to_owned(),
            player: seen.player,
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

    fn at(player: u16, head: Vec2, away: f32) -> Seen {
        Seen {
            player: player.into(),
            head,
            away,
        }
    }

    #[test]
    fn everyone_always_has_a_name_over_their_head() {
        // All of them are at nearly the same place, and some are very far away.
        let crowd: Vec<Seen> = (0..60)
            .map(|player| {
                at(
                    player,
                    vec2(400.0 + f32::from(player), 300.0),
                    f32::from(player) * 9.0,
                )
            })
            .collect();
        let marks = arrange(VIEW, crowd.clone(), |_| false, |_| "someone", wide);
        assert_eq!(marks.len(), crowd.len());
        for seen in crowd {
            let own = marks.iter().filter(|mark| mark.player == seen.player);
            let [own] = own.collect::<Vec<_>>()[..] else {
                panic!("there should be one name");
            };
            assert_eq!((&*own.text, own.area.max.y), ("someone", 300.0));
            assert!((own.area.center().x - seen.head.x).abs() < 1e-3);
        }
    }

    #[test]
    fn near_and_picked_people_are_above_others() {
        let place = Vec2::splat(300.0);
        let seen = [(1, 50.0), (2, 9.0), (3, 90.0), (4, 20.0)];
        let seen = seen.map(|(player, away)| at(player, place, away));
        let marks = arrange(
            VIEW,
            seen.into(),
            |player| player == 3.into(),
            |_| "x",
            wide,
        );
        let order: Vec<usize> = marks.iter().map(|mark| mark.player.index()).collect();
        assert_eq!(order, [1, 4, 2, 3]);
        assert_eq!(
            (marks[2].symbol, marks[3].symbol),
            (Symbol::None, Symbol::Picked)
        );
    }

    #[test]
    fn names_stay_inside_of_the_view() {
        let corners = [Vec2::ZERO, vec2(VIEW.x, 0.0), vec2(0.0, VIEW.y), VIEW];
        let view = Rect::from_corners(Vec2::ZERO, VIEW);
        for head in corners
            .into_iter()
            .chain([vec2(3.0, 300.0), vec2(300.0, -90.0)])
        {
            for is_picked in [false, true] {
                let seen = vec![at(3, head, 1.0)];
                let marks = arrange(VIEW, seen, |_| is_picked, |_| "someone", wide);
                let area = marks[0].area;
                assert_eq!(view.union(area), view, "{area:?} leaves the view");
                assert!(marks[0].head >= area.min.x && marks[0].head <= area.max.x);
            }
        }
    }

    #[test]
    fn a_name_has_the_same_size_wherever_it_goes() {
        let size = |x: f32| {
            let seen = vec![at(1, vec2(x, 100.0), 1.0)];
            let mark = arrange(VIEW, seen, |_| false, |_| "Anna", |_| 33.3).remove(0);
            (mark.area.width(), (mark.head - mark.area.min.x).round())
        };
        let steps = (0..1000).map(|step| size(300.0 + step as f32 * 0.137));
        let steps: Vec<_> = steps.collect();
        assert!(steps.iter().all(|one| *one == steps[0]), "{:?}", steps[0]);
    }
}
