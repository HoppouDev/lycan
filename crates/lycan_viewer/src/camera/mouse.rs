//! Lets the mouse look around, move the map and pick people.

use bevy::camera_controller::pan_orbit_camera::prelude::*;
use bevy::math::DVec3;
use bevy::prelude::*;
use lycan_render::{Rays, Terrain};

use super::flight::Flight;
use super::follow::{Followed, eyes};
use super::hit::anchor;
use super::pilot::{Move, Pilot};
use super::pose::tilted;
use crate::objects::handles::Handles;
use crate::people::Selection;
use crate::status::Status;
use crate::view::{Dimensions, View};
use crate::workshop::Built;

/// Is how far the camera turns when the mouse moves by one step, in radians.
const LOOK: f32 = 0.0015;
/// Is how far the mouse can slip in a click, in pixels.
pub(crate) const SLIP: f32 = 4.0;
/// Is how much faster the wheel zooms than Slint scrolls, which is right for a list.
const WHEEL: f32 = 2.5;
/// Takes the camera out of someone's eyes, and changes nothing else.
const LEAVE: Move = Move::Zoom(1.0);

/// Is what the mouse does to the view, with places in pixels from its upper left corner.
#[derive(Clone, Copy, Debug, Message, PartialEq)]
pub(crate) enum Touch {
    Press {
        place: Vec2,
        /// Is false for buttons that only drag.
        picks: bool,
    },
    Move(Vec2),
    /// Is how far the mouse moved while the window holds it, so that it has no place.
    Turn(Vec2),
    /// Lets go, and picks someone in this way if it was a click.
    Release(Selection),
    Scroll {
        place: Vec2,
        by: f32,
    },
    /// Is a second click at the same place.
    Again(Vec2),
}

/// Is a click on a place in the view.
#[derive(Clone, Copy, Debug, Message, PartialEq)]
pub(crate) struct Click {
    pub(crate) place: Vec2,
    pub(crate) selection: Selection,
    /// Is what is at that place in the world, for a second click.
    pub(crate) again: Option<Vec3>,
}

/// Is what the mouse holds.
#[derive(Debug, Default)]
pub(crate) struct Hand {
    /// Is where a button was pressed, and whether it can pick someone there.
    pressed: Option<(Vec2, bool)>,
    last: Vec2,
    is_dragging: bool,
}

/// Is the camera while the mouse moves it.
struct Steering<'a, 'w, 's> {
    camera: &'a Camera,
    transform: &'a GlobalTransform,
    rays: &'a Rays,
    controller: &'a mut PanOrbitCamera,
    built: Option<&'a Built>,
    terrain: Terrain<'w, 's>,
    /// Is where the eyes of whoever is followed are.
    person: Option<Vec3>,
    /// Says whether the camera looks out of someone's eyes.
    has_eyes: bool,
    /// Is set on the way to 2D, where stopping would leave the camera at any angle.
    is_turning: bool,
    /// Is how far the mouse moved the view.
    moved: Vec2,
    scrolled: f32,
}

impl Steering<'_, '_, '_> {
    /// Returns the point under the mouse as the camera sees it.
    fn find(&mut self, mouse: Vec2) -> Option<DVec3> {
        let view = (self.camera, self.transform, &*self.controller);
        anchor(mouse, view, self.rays, self.built, &mut self.terrain)
    }

    /// Follows the mouse to a place, and returns what that asks the camera to do by itself.
    fn drag(&mut self, hand: &mut Hand, pilot: &mut Pilot, place: Vec2) -> Option<Move> {
        let (start, _) = hand.pressed.filter(|_| !self.is_turning)?;
        if !hand.is_dragging && place.distance(start) > SLIP {
            hand.is_dragging = true;
            if self.has_eyes {
                return Some(LEAVE);
            }
            pilot.let_go();
            if pilot.dimensions.is_flat() {
                let below = self.find(start);
                self.controller.start_pan(below);
            }
        }
        if hand.is_dragging {
            self.moved += place - hand.last;
        }
        hand.last = place;
        None
    }

    /// Ends what the mouse did, and returns the click if it was one.
    fn release(&mut self, hand: &mut Hand, selection: Selection) -> Option<Click> {
        let hand = std::mem::take(hand);
        if hand.is_dragging {
            self.controller.end_move();
            return None;
        }
        let (place, _) = hand.pressed.filter(|(_, picks)| *picks)?;
        Some(Click {
            place,
            selection,
            again: None,
        })
    }

    /// Zooms toward whoever is followed, or else toward a place.
    fn zoom(&mut self, place: Vec2, by: f32) {
        self.scrolled += by * WHEEL;
        if let Some(size) = self
            .camera
            .logical_viewport_size()
            .filter(|_| self.person.is_some())
        {
            // More at once would take the camera past them.
            self.scrolled = self.scrolled.min(size.y / 4.0);
        }
        if !self.controller.is_actively_controlled() {
            let to_view = self.transform.affine().inverse();
            let person = self.person.map(|eyes| to_view.transform_point3(eyes));
            let goal = person.map(Vec3::as_dvec3).or_else(|| self.find(place));
            // Beyond them, the wheel would lose whoever is followed.
            self.controller.zoom_limits.zoom_through_objects = person.is_none();
            self.controller.start_zoom(goal);
        }
    }

    /// Returns the second click at a place, if anything is there.
    fn again(&mut self, place: Vec2) -> Option<Click> {
        let below = self.find(place)?.as_vec3();
        Some(Click {
            place,
            selection: Selection::Replace,
            again: Some(self.transform.transform_point(below)),
        })
    }
}

/// Lets the mouse look around in 3D, and move the map in 2D.
///
/// The wheel changes how fast the camera flies, or how near it is where it doesn't fly.
#[expect(
    clippy::too_many_arguments,
    reason = "Bevy gives systems everything they use as a parameter"
)]
pub(crate) fn steer(
    mut touches: MessageReader<Touch>,
    mut hand: Local<Hand>,
    camera: Single<
        (
            &Camera,
            &GlobalTransform,
            &Rays,
            &mut Transform,
            &mut PanOrbitCamera,
        ),
        With<View>,
    >,
    built: Option<Res<Built>>,
    terrain: Terrain,
    followed: Followed,
    handles: Res<Handles>,
    mut pilot: ResMut<Pilot>,
    mut flight: ResMut<Flight>,
    mut status: ResMut<Status>,
    mut moves: MessageWriter<Move>,
    mut clicks: MessageWriter<Click>,
) {
    let (camera, transform, rays, mut pose, mut controller) = camera.into_inner();
    let person = followed.person().map(eyes);
    let mut steering = Steering {
        camera,
        transform,
        rays,
        controller: &mut controller,
        built: built.as_deref(),
        terrain,
        person,
        has_eyes: followed.eyes().is_some(),
        is_turning: pilot.dimensions.is_flat() && !Dimensions::of(camera).is_flat(),
        moved: Vec2::ZERO,
        scrolled: 0.0,
    };
    for touch in touches.read() {
        match *touch {
            // The mouse holds the handle, and not the view.
            Touch::Press { place, .. } | Touch::Again(place) if handles.at(place).is_some() => {
                *hand = Hand::default();
            }
            Touch::Press { place, picks } => {
                *hand = Hand {
                    pressed: Some((place, picks)),
                    last: place,
                    is_dragging: false,
                };
            }
            Touch::Move(place) => {
                moves.write_batch(steering.drag(&mut hand, &mut pilot, place));
            }
            Touch::Turn(by) if hand.pressed.is_some() && !steering.is_turning => {
                hand.is_dragging = true;
                steering.moved += by;
            }
            Touch::Release(selection) => {
                clicks.write_batch(steering.release(&mut hand, selection));
            }
            Touch::Scroll { .. } if steering.has_eyes => drop(moves.write(LEAVE)),
            Touch::Scroll { .. } if steering.is_turning => {}
            Touch::Turn(_) => {}
            Touch::Scroll { by, .. } if !pilot.dimensions.is_flat() && person.is_none() => {
                flight.change(by);
                // Anything else that is there matters more.
                if matches!(*status, Status::Idle | Status::Speed(_)) {
                    *status = Status::Speed(flight.0);
                }
            }
            Touch::Scroll { place, by } => {
                pilot.let_go();
                steering.zoom(place, by);
            }
            Touch::Again(place) => {
                clicks.write_batch(steering.again(place));
            }
        }
    }
    let (mut moved, scrolled, has_eyes) = (steering.moved, steering.scrolled, steering.has_eyes);
    // Each change of the camera draws the view again, also one by nothing.
    if !pilot.dimensions.is_flat() && !has_eyes && moved != Vec2::ZERO {
        // Someone who is followed stays in the middle.
        look_around(&mut pose, person, std::mem::take(&mut moved));
    }
    push(&mut controller, moved, scrolled);
}

/// Moves and zooms the camera where it does not fly.
fn push(controller: &mut PanOrbitCamera, moved: Vec2, scrolled: f32) {
    if controller.motion_inputs().is_none() {
        return;
    }
    controller.send_screenspace_input(moved);
    controller.send_zoom_input(scrolled);
    let window = controller.smoothing.zoom.mul_f32(2.0);
    let is_zooming = controller.current_motion.is_zooming_only();
    let inputs = controller.motion_inputs();
    if is_zooming && inputs.is_some_and(|inputs| inputs.zoom_velocity_abs(window) <= 0.0) {
        controller.end_move();
    }
}

/// Looks where the mouse moves, on the spot or around someone.
fn look_around(transform: &mut Transform, person: Option<Vec3>, by: Vec2) {
    let before = transform.rotation;
    let turned = Quat::from_rotation_y(-by.x * LOOK) * before;
    transform.rotation = tilted(turned, -by.y * LOOK).normalize();
    if let Some(center) = person {
        let away = before.inverse() * (transform.translation - center);
        transform.translation = center + transform.rotation * away;
    }
}

#[cfg(test)]
mod tests {

    use super::*;

    #[test]
    fn the_mouse_looks_around_on_the_spot_or_around_someone() {
        let start = Transform::from_xyz(0.0, 2.0, 10.0);
        let mut view = start;
        look_around(&mut view, None, vec2(100.0, 0.0));
        assert_eq!(view.translation, start.translation);
        assert!(view.forward().x > 0.1, "it looks to the right");
        look_around(&mut view, None, vec2(0.0, -100.0));
        assert!(view.forward().y > 0.1, "it looks up");
        // However far the mouse goes, the view never stands on its head.
        look_around(&mut view, None, vec2(0.0, -1e5));
        assert!(view.forward().y > 0.999 && view.up().y > -0.001);

        let center = Vec3::Y * 2.0;
        let mut view = start;
        look_around(&mut view, Some(center), vec2(300.0, 200.0));
        assert!((view.translation.distance(center) - 10.0).abs() < 0.001);
        let to_center = (center - view.translation).normalize();
        assert!(view.forward().distance(to_center) < 0.001);
    }
}
