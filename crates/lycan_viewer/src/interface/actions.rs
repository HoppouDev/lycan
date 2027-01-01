//! Does what keys, buttons and the mouse ask for.

use std::time::Duration;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use lycan_recording::{Moment, PlayerId};
use lycan_render::{Look, Objects};
use lycan_volume::FARTHEST;
use lycan_window::Action;

use crate::camera::{Move, Pilot};
use crate::interface::keys::Wish;
use crate::interface::parts::Front;
use crate::interface::parts::objects::{self, Catalog};
use crate::interface::parts::people::{List, SORTS};
use crate::interface::parts::player::{End, Hovered, SPEEDS, set_end};
use crate::interface::parts::voxels::{
    DETAILS, LOOKS, RESOLUTIONS, SHADOWS, TEXTURES, WEATHERS, least,
};
use crate::objects::Inspector;
use crate::people::{Chosen, Selection};
use crate::picture::TakePicture;
use crate::playback::Playback;
use crate::recording::Opened;
use crate::settings::{PictureSize, Settings, Viewpoint, WeatherChoice};
use crate::status::Status;
use crate::text::SHORT;

/// Is how much closer the camera comes with each step.
const ZOOM: f32 = 1.5;
/// Is how far the camera stays away from an object, as a part of its size.
const AWAY: f32 = 1.5;
/// Is how close the camera comes to the smallest objects, in meters.
const CLOSEST: f32 = 1.0;

/// Has the sizes of pictures in the order of their menu.
pub(crate) const PICTURES: [PictureSize; 3] =
    [PictureSize::View, PictureSize::Uhd, PictureSize::Uhd2];

/// Is everything that wishes change.
#[derive(SystemParam)]
struct Controls<'w> {
    front: NonSend<'w, Front>,
    settings: ResMut<'w, Settings>,
    pilot: Res<'w, Pilot>,
    playback: ResMut<'w, Playback>,
    chosen: ResMut<'w, Chosen>,
    list: ResMut<'w, List>,
    inspector: ResMut<'w, Inspector>,
    catalog: ResMut<'w, Catalog>,
    objects: ResMut<'w, Objects>,
    hovered: ResMut<'w, Hovered>,
    status: ResMut<'w, Status>,
    opened: Option<Res<'w, Opened>>,
    moves: MessageWriter<'w, Move>,
    pictures: MessageWriter<'w, TakePicture>,
}

/// Is what `Esc` goes back from, the first of these that applies.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    Search,
    Object,
    Camera,
    Only,
    Chosen,
}

/// Returns the first step that applies.
fn step_back(applies: impl Fn(Step) -> bool) -> Option<Step> {
    use Step::{Camera, Chosen, Object, Only, Search};
    let steps = [Search, Object, Camera, Only, Chosen];
    steps.into_iter().find(|step| applies(*step))
}

/// Returns the value after or before one in a list, and stays at its ends.
pub(crate) fn next<T: Copy>(values: &[T], is_current: impl Fn(&T) -> bool, by: isize) -> T {
    let at = values.iter().position(is_current).unwrap_or_default();
    values[at.saturating_add_signed(by).min(values.len() - 1)]
}

/// Lets the world do what keys and buttons ask for.
pub(super) fn add(app: &mut App) {
    app.add_message::<Wish>().add_systems(PreUpdate, act);
}

/// Does everything that was asked for.
fn act(mut asked: MessageReader<Wish>, mut controls: Controls) {
    for wish in asked.read() {
        controls.act(*wish);
    }
}

impl Controls<'_> {
    fn act(&mut self, Wish(action, value): Wish) {
        // Without a recording, there is nothing to change.
        if self.opened.is_none() && action != Action::Dismiss {
            return;
        }
        if self.inspector.is_open && self.act_on_objects(action, value) {
            return;
        }
        match action {
            Action::Scene => {
                self.inspector.is_open = value != 0;
                // Both lists share the field of the search, which is empty now.
                self.list.find(String::new());
                self.catalog.find(String::new());
            }
            Action::Walk | Action::WalkAdding => {
                let Some(player) = self.list.from(self.chosen.last(), value) else {
                    return;
                };
                match action {
                    Action::WalkAdding => self.chosen.add(player),
                    _ => self.chosen.pick(player),
                }
            }
            Action::Pick => self.click(value, Selection::Replace),
            Action::Toggle => self.click(value, Selection::Toggle),
            Action::Clear => {
                *self.chosen = Chosen::default();
                self.settings.let_go();
            }
            Action::GoThere => self.go_there(),
            Action::Sort => self.list.sort(SORTS[value as usize % SORTS.len()]),
            Action::Only => {
                self.settings.only_chosen = !self.settings.only_chosen;
                if self.chosen.last().is_none() {
                    self.chosen.pick(PlayerId::YOU);
                }
            }
            Action::Follow | Action::Eyes => self.look(action, value),
            Action::Everything => {
                self.settings.viewpoint = Viewpoint::Free;
                self.moves.write(Move::Everything);
            }
            Action::Above => drop(self.moves.write(Move::Above)),
            Action::Turn => drop(self.moves.write(Move::Turn(value as f32))),
            Action::Tilt => drop(self.moves.write(Move::Tilt(value as f32))),
            Action::ZoomIn => drop(self.moves.write(Move::Zoom(1.0 / ZOOM))),
            Action::ZoomOut => drop(self.moves.write(Move::Zoom(ZOOM))),
            Action::Save => {
                let size = PICTURES[value as usize % PICTURES.len()];
                self.settings.picture = size;
                self.pictures.write(TakePicture(size));
            }
            Action::Dismiss => *self.status = Status::Idle,
            Action::Leave => self.leave(),
            Action::Voxels => self.settings.has_voxels = !self.settings.has_voxels,
            Action::People => self.settings.has_people = !self.settings.has_people,
            Action::Names => self.settings.has_names = !self.settings.has_names,
            Action::Animals => self.settings.has_animals = !self.settings.has_animals,
            Action::Trails => self.settings.has_trails = !self.settings.has_trails,
            Action::Map => self.settings.has_map = !self.settings.has_map,
            Action::Cut => self.settings.cuts_trees = !self.settings.cuts_trees,
            Action::Mist => self.settings.has_mist = !self.settings.has_mist,
            Action::Resolution => {
                self.settings.resolution = RESOLUTIONS[value as usize % RESOLUTIONS.len()];
            }
            Action::Textures => {
                self.settings.textures = TEXTURES[value as usize % TEXTURES.len()];
            }
            Action::Shadows => {
                (self.settings.shadows, _) = SHADOWS[value as usize % SHADOWS.len()];
            }
            Action::Edges => {
                self.settings.has_smooth_edges = !self.settings.has_smooth_edges;
            }
            Action::Weather => {
                let weather = WEATHERS[value as usize % WEATHERS.len()];
                self.settings.weather = weather;
                // All fog of that weather is mist.
                self.settings.has_mist |= weather == WeatherChoice::Fog;
            }
            Action::NextLook | Action::Look | Action::Detail | Action::Reach | Action::Least => {
                self.act_on_voxels(action, value);
            }
            _ => self.act_on_time(action, value),
        }
    }

    /// Does what is about objects while those are listed, and returns whether it was.
    fn act_on_objects(&mut self, action: Action, value: i32) -> bool {
        let picked = self.inspector.picked();
        match action {
            Action::Walk | Action::WalkAdding => {
                let next = self.catalog.from(picked, value);
                self.inspector.pick(next);
            }
            Action::PickObject => self.inspector.pick(usize::try_from(value).ok()),
            Action::Clear => self.inspector.pick(None),
            Action::ShowObject => {
                if let Some(object) = picked {
                    let is_shown = self.objects.is_visible(object);
                    self.objects.show(object, !is_shown);
                }
            }
            Action::ShowCollider => {
                if let Some(object) = picked {
                    let is_outlined = self.objects.is_outlined(object);
                    self.objects.outline(object, !is_outlined);
                }
            }
            Action::SwitchCollision => {
                if let Some(object) = picked {
                    let is_passable = self.objects.is_passable(object);
                    self.objects.let_pass(object, !is_passable);
                }
            }
            Action::ResetObject => {
                if let Some(object) = picked {
                    self.objects.reset(object);
                }
            }
            Action::Sort => {
                let sort = objects::SORTS[value as usize % objects::SORTS.len()];
                self.catalog.sort(sort);
            }
            Action::Follow => {
                let space = picked.and_then(|picked| self.objects.space(picked));
                self.moves.write_batch(space.map(|space| Move::To {
                    place: space.translation,
                    distance: (space.scale.length() * AWAY).max(CLOSEST),
                }));
            }
            // Nobody can see who would be meant.
            Action::GoThere => {}
            _ => return false,
        }
        true
    }

    /// Chooses the person with the id that the window has.
    fn click(&mut self, value: i32, selection: Selection) {
        if let Some(player) = value.try_into().ok().and_then(PlayerId::new) {
            self.chosen.click(player, selection, &mut self.settings);
        }
    }

    fn act_on_time(&mut self, action: Action, value: i32) {
        let Some(opened) = &self.opened else {
            return;
        };
        let end = opened.end;
        let now = Moment::from(self.playback.moment);
        let asked = Moment::from_millis(value.max(0) as u32);
        let speed = self.settings.speed;
        match action {
            Action::Play => self.playback.toggle(opened),
            Action::KeepUp => self.playback.keep_up(opened),
            Action::Skip => {
                let by = Duration::from_secs(value.unsigned_abs().into());
                let now = self.playback.moment;
                let moment = match value {
                    ..0 => now.saturating_sub(by),
                    _ => now + by,
                };
                self.playback.go_to(moment.min(end.since_begin()));
            }
            Action::Seek => {
                self.playback.jump(asked.min(end).since_begin());
                self.playback.is_held = true;
            }
            Action::Drag => self.playback.go_to(asked.min(end).since_begin()),
            Action::Drop => self.playback.is_held = false,
            Action::Hover => self.hovered.0 = u32::try_from(value).ok().map(Moment::from_millis),
            Action::GoToEvent => self.go_to_event(value as usize),
            Action::GoBack => {
                self.playback.go_back();
                if matches!(*self.status, Status::Jumped(_)) {
                    *self.status = Status::Idle;
                }
            }
            Action::Faster => self.settings.speed = next(&SPEEDS, |other| *other == speed, 1),
            Action::Slower => self.settings.speed = next(&SPEEDS, |other| *other == speed, -1),
            Action::Speed => self.settings.speed = SPEEDS[value as usize % SPEEDS.len()],
            Action::FromHere => set_end(&mut self.settings, End::Start, now, end),
            Action::UntilHere => set_end(&mut self.settings, End::Stop, now, end),
            Action::MoveStart => set_end(&mut self.settings, End::Start, asked, end),
            Action::MoveEnd => set_end(&mut self.settings, End::Stop, asked, end),
            Action::Whole => self.settings.time = Moment::BEGIN..Moment::MAX,
            Action::Grow => self.settings.grows = !self.settings.grows,
            Action::Steady => self.settings.is_steady = !self.settings.is_steady,
            Action::Calm => self.settings.is_calm = !self.settings.is_calm,
            _ => {}
        }
    }

    fn act_on_voxels(&mut self, action: Action, value: i32) {
        let settings = &mut *self.settings;
        match action {
            Action::NextLook => {
                settings.look = match settings.look {
                    Look::Surface => Look::Fog,
                    Look::Fog | Look::Flat => Look::Surface,
                }
            }
            Action::Look => settings.look = LOOKS[value as usize % LOOKS.len()],
            Action::Detail => settings.detail = DETAILS[value as usize % DETAILS.len()],
            Action::Reach => settings.reach = (value.max(1) as usize).min(FARTHEST),
            Action::Least => settings.least = least(value),
            _ => {}
        }
    }

    /// Lets the camera follow someone or look out of their eyes, or stops that.
    ///
    /// With a `value`, it never stops.
    fn look(&mut self, action: Action, value: i32) {
        let viewpoint = match action {
            // A map never looks to the side, so it only follows them.
            Action::Eyes if !self.pilot.dimensions.is_flat() => Viewpoint::Eyes,
            _ => Viewpoint::Follow,
        };
        if self.settings.viewpoint == viewpoint && value == 0 {
            self.settings.viewpoint = Viewpoint::Free;
            return;
        }
        // The card of the followed person has the button that stops it.
        if self.chosen.last().is_none() {
            self.chosen.pick(PlayerId::YOU);
        }
        self.go_there();
        self.settings.viewpoint = viewpoint;
    }

    /// Goes to the nearest moment at which the picked person was here.
    fn go_there(&mut self) {
        let (Some(opened), Some(player)) = (&self.opened, self.chosen.last()) else {
            return;
        };
        let now = opened.known(self.playback.moment);
        let nearest = opened.diary.nearest(player, now);
        if let Some(moment) = nearest.filter(|moment| *moment != now) {
            let time = opened.date(moment, SHORT);
            let name = opened.name(player);
            *self.status = Status::Jumped(format!("Went to {time}, when {name} was here"));
            self.playback.jump(moment.since_begin());
        }
    }

    /// Goes to when someone came or left, and picks them.
    fn go_to_event(&mut self, index: usize) {
        let Some(opened) = &self.opened else {
            return;
        };
        let Some(event) = opened.diary.events(Moment::MAX).get(index) else {
            return;
        };
        self.playback.jump(event.time.since_begin());
        if let [(player, _)] = event.people[..] {
            self.chosen.pick(player);
        }
        let time = opened.date(event.time, SHORT);
        *self.status = Status::Jumped(format!("Went to {time}"));
    }

    /// Goes back one step.
    fn leave(&mut self) {
        let step = step_back(|step| match step {
            Step::Search => !self.list.search().is_empty() || !self.catalog.search().is_empty(),
            Step::Object => self.inspector.picked().is_some(),
            Step::Camera => self.settings.viewpoint != Viewpoint::Free,
            Step::Only => self.settings.only_chosen,
            Step::Chosen => self.chosen.last().is_some(),
        });
        match step {
            Some(Step::Search) => {
                self.list.find(String::new());
                self.catalog.find(String::new());
                if let Some(window) = self.front.window() {
                    window.invoke_clear_search();
                }
            }
            Some(Step::Object) => self.inspector.pick(None),
            Some(Step::Camera) => self.settings.viewpoint = Viewpoint::Free,
            Some(Step::Only) => self.settings.only_chosen = false,
            Some(Step::Chosen) => *self.chosen = Chosen::default(),
            None => *self.status = Status::Idle,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape_goes_back_from_the_outside_to_the_inside() {
        use Step::{Camera, Chosen, Only, Search};
        let mut open = vec![Chosen, Only, Camera, Search];
        let mut left = Vec::new();
        while let Some(step) = step_back(|step| open.contains(&step)) {
            open.retain(|other| *other != step);
            left.push(step);
        }
        assert_eq!(left, [Search, Camera, Only, Chosen]);
    }

    #[test]
    fn values_stop_at_both_ends() {
        let step = |from: f32, by| next(&SPEEDS, |other| *other == from, by);
        assert_eq!(
            [step(1.0, -1), step(1.0, 1), step(1000.0, 1)],
            [1.0, 10.0, 1000.0]
        );
    }
}
