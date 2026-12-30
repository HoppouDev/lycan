//! Marks everyone in the view at every distance, with names where there is room.

mod layout;

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::window::RequestRedraw;
use lycan_recording::PlayerId;
use lycan_render::Terrain;
use lycan_window::{MainWindow, Mark as Shown, Show, Symbol};
use slint::{ComponentHandle, Model};

use self::layout::{Mark, SIZE, Seen, arrange, name_loners};
use super::{Front, fill};
use crate::camera::{Click, Followed, Move};
use crate::figures::{HEIGHT, RADIUS};
use crate::objects::Inspector;
use crate::people::{Chosen, Crowd};
use crate::playback::Someone;
use crate::recording::Opened;
use crate::settings::{Settings, Viewpoint};
use crate::view::View;

/// Is how near a click has to be to someone far away, in pixels.
const REACH: f32 = 8.0;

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

/// Puts a mark on everyone in the view.
#[expect(
    clippy::too_many_arguments,
    reason = "Bevy gives systems everything they use as a parameter"
)]
pub(super) fn place(
    front: NonSend<Front>,
    crowd: Res<Crowd>,
    chosen: Res<Chosen>,
    opened: Option<Res<Opened>>,
    followed: Followed,
    settings: Res<Settings>,
    camera: Single<(&Camera, &GlobalTransform), With<View>>,
    (mouse, inspector): (Res<Mouse>, Res<Inspector>),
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
    let has_names = settings.has_people && settings.has_names;
    let people = crowd.people().iter().filter(|_| has_names);
    let eyes = followed.eyes();
    let seen = people.filter(|someone| Some(someone.player) != eyes);
    let seen = seen.filter_map(|someone| see(someone, camera, eye, size));
    let seen: Vec<Seen> = seen.collect();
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
    let mut list = arrange(size, &seen, &named(&chosen), &marks.0, name, &mut wide);
    name_loners(&mut list, size, &marks.0, name, &mut wide);
    // Clicks pick objects while those are listed.
    let mouse = mouse.0.filter(|_| !inspector.is_open);
    let below = mouse.and_then(|mouse| {
        let at = list.iter().position(|mark| mark.area.contains(mouse))?;
        let mut mark = list.remove(at);
        if mark.symbol == Symbol::Group || mark.text.is_empty() {
            mark.name(name(mark.people[0]), size, &mut wide);
        }
        // Whatever the mouse points at is above everything else.
        list.push(mark);
        Some(list.len() - 1)
    });
    show(&window, &list, below, &mut redraw);
    marks.0 = list;
}

/// Returns where someone is on a view of some size, if they are on it.
fn see(someone: &Someone, camera: &Camera, eye: &GlobalTransform, size: Vec2) -> Option<Seen> {
    let on_view = |place: Vec3| camera.world_to_viewport(eye, place).ok();
    let head = on_view(someone.place + Vec3::Y * HEIGHT)?;
    let is_inside = Rect::from_corners(Vec2::ZERO, size).contains(head);
    is_inside.then(|| Seen {
        player: someone.player,
        head,
        height: on_view(someone.place).map_or(0.0, |feet| feet.distance(head)),
    })
}

/// Returns who always has a name, which are all chosen people and you.
fn named(chosen: &Chosen) -> Vec<PlayerId> {
    let last = chosen.last();
    let others = chosen.players().filter(|player| Some(*player) != last);
    let mut named: Vec<PlayerId> = last.into_iter().chain(others).collect();
    if !named.contains(&PlayerId::YOU) {
        named.push(PlayerId::YOU);
    }
    named
}

/// Fills the marks of the window, of which the one at `below` is under the mouse.
fn show(
    window: &MainWindow,
    marks: &[Mark],
    below: Option<usize>,
    redraw: &mut MessageWriter<RequestRedraw>,
) {
    let shown = marks.iter().enumerate().map(|(index, mark)| Shown {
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
    fill(&model, shown, redraw);
    show.set_has_mark_below(below.is_some());
}

/// Chooses whoever was clicked, by their mark or their figure, or else an object, or goes closer.
#[expect(
    clippy::too_many_arguments,
    reason = "Bevy gives systems everything they use as a parameter"
)]
pub(crate) fn click(
    mut clicks: MessageReader<Click>,
    camera: Single<(&Camera, &GlobalTransform), With<View>>,
    crowd: Res<Crowd>,
    marks: Res<Marks>,
    mut terrain: Terrain,
    mut inspector: ResMut<Inspector>,
    mut settings: ResMut<Settings>,
    mut chosen: ResMut<Chosen>,
    mut moves: MessageWriter<Move>,
) {
    let (camera, eye) = *camera;
    for click in clicks.read() {
        if inspector.is_open {
            let ray = camera.viewport_to_world(eye, click.place).ok();
            match click.again {
                Some(below) => drop(moves.write(Move::Closer(below))),
                None => {
                    let object = ray.and_then(|ray| terrain.object(ray));
                    let picked = object.or(inspector.picked());
                    inspector.pick(picked);
                }
            }
            continue;
        }
        let mut marks = marks.0.iter().rev();
        let mark = marks.find(|mark| mark.area.contains(click.place));
        if let Some(group) = mark.filter(|mark| mark.is_group()) {
            let places = group.people.iter().filter_map(|player| crowd.find(*player));
            let places: Vec<Vec3> = places.map(|someone| someone.place).collect();
            if !places.is_empty() {
                let middle = places.iter().sum::<Vec3>() / places.len() as f32;
                moves.write(Move::Closer(middle));
            }
            continue;
        }
        let has_people = settings.has_people;
        let figure = || figure_at(click.place, crowd.people(), camera, eye);
        let figure = || has_people.then(figure).flatten();
        let player = mark.map(|mark| mark.people[0]).or_else(figure);
        match (player, click.again) {
            (Some(player), None) => chosen.click(player, click.selection, &mut settings),
            (Some(player), Some(_)) => {
                chosen.add(player);
                settings.viewpoint = Viewpoint::Follow;
            }
            (None, Some(below)) => drop(moves.write(Move::Closer(below))),
            (None, None) => {}
        }
    }
}

/// Returns whose figure is at a place on the view, the nearest first.
fn figure_at(
    place: Vec2,
    people: &[Someone],
    camera: &Camera,
    eye: &GlobalTransform,
) -> Option<PlayerId> {
    let on_view = |place: Vec3| camera.world_to_viewport_with_depth(eye, place).ok();
    let clicked = people.iter().filter_map(|someone| {
        let feet = on_view(someone.place)?;
        let head = on_view(someone.place + Vec3::Y * HEIGHT)?;
        let radius = (head.xy().distance(feet.xy()) * RADIUS / HEIGHT).max(REACH);
        let body = Segment2d::new(feet.xy(), head.xy());
        let is_hit = body.closest_point(place).distance(place) <= radius;
        is_hit.then_some((someone.player, feet.z))
    });
    let nearest = clicked.min_by(|(_, a), (_, b)| a.total_cmp(b));
    nearest.map(|(player, _)| player)
}
