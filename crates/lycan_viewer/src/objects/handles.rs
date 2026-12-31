//! Shows handles that move, turn and resize the picked object while the mouse drags them.
//!
//! They follow the axes of the map, so that they change the same numbers as the card of the object.

use bevy::camera::visibility::RenderLayers;
use bevy::gizmos::transform_gizmo::{
    intersect_plane, point_to_segment_dist, translation_plane_normal,
};
use bevy::prelude::*;
use lycan_recording::METERS;
use lycan_render::Objects;
use lycan_render::colors::{Rgb, color};

use super::{FARTHEST, Inspector, SIZES, size};
use crate::camera::{Stir, Touch};
use crate::interface::parts::marks::Mouse;
use crate::people::{CORAL, WHITE};
use crate::picture::Painter;
use crate::settings::Settings;
use crate::view::{VIEW_LAYER, View};

/// Is how large the rings are, in pixels from their middle.
const RING: f32 = 80.0;
/// Is how much farther out arrows end, then their letters, and the knob that resizes.
const ARROW: f32 = 1.4;
const LETTER: f32 = 1.6;
const KNOB: f32 = 1.3;
/// Is where the part of an arrow begins that can be dragged.
const SHAFT: f32 = 0.2;
/// Is how many parts of a ring are straight.
const PARTS: u32 = 48;
/// Is how close the mouse has to be, in pixels.
const NEAR: f32 = 8.0;
/// Is the least angle between the view and what a handle moves in, as a sine.
const STEEP: f32 = 0.15;
/// Has the letter and the color of each axis, whose letter matters more.
const AXES: [(&str, Rgb); 3] = [
    ("X", [255, 112, 112]),
    ("Y", [128, 220, 112]),
    ("Z", [120, 170, 255]),
];

/// Are the lines of handles, which are thicker than others.
#[derive(Default, GizmoConfigGroup, Reflect)]
pub(crate) struct Lines;

/// Is something that the mouse can drag, with the number of its axis on the map.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Handle {
    Move(usize),
    Turn(usize),
    Size,
}

/// Has the handles that are shown.
#[derive(Debug, Default, Resource)]
pub(crate) struct Handles {
    /// Is where each one is in the view, in pixels.
    lines: Vec<(Handle, Vec<Vec2>)>,
    held: Option<Held>,
}

/// Is a handle that is dragged, with how everything was before.
#[derive(Clone, Copy, Debug)]
struct Held {
    object: usize,
    handle: Handle,
    place: Transform,
    /// Is where the mouse took it.
    from: Vec3,
}

impl Handles {
    /// Returns the handle at a place in the view.
    pub(crate) fn at(&self, place: Vec2) -> Option<Handle> {
        let away = |line: &[Vec2]| {
            let parts = line.windows(2);
            let parts = parts.map(|ends| point_to_segment_dist(place, ends[0], ends[1]));
            parts.fold(f32::INFINITY, f32::min)
        };
        let all = self
            .lines
            .iter()
            .map(|(handle, line)| (*handle, away(line)));
        let (handle, away) = all.min_by(|a, b| a.1.total_cmp(&b.1))?;
        (away <= NEAR).then_some(handle)
    }
}

impl Handle {
    /// Returns where a ray meets what the handle moves in.
    fn meet(self, ray: Ray3d, center: Vec3, forward: Vec3) -> Option<Vec3> {
        let normal = match self {
            Handle::Move(axis) => translation_plane_normal(ray, direction(axis)),
            Handle::Turn(axis) => direction(axis),
            Handle::Size => forward,
        };
        let at = intersect_plane(ray, normal, center)?;
        // The other side of the plane is behind the camera.
        ((at - ray.origin).dot(*ray.direction) > 0.0).then_some(at)
    }
}

impl Held {
    /// Returns where the object belongs when the mouse is somewhere else.
    fn follow(&self, to: Vec3) -> Transform {
        let mut place = self.place;
        let center = center(&place);
        let (from, to) = (self.from - center, to - center);
        match self.handle {
            Handle::Move(axis) => {
                let by = (to - from).dot(direction(axis)) / METERS;
                let moved = place.translation[axis] + by;
                place.translation[axis] = moved.clamp(-FARTHEST, FARTHEST);
            }
            Handle::Turn(axis) => {
                let angle = f32::atan2(from.cross(to).dot(direction(axis)), from.dot(to));
                let turn = Quat::from_axis_angle(Vec3::AXES[axis], angle);
                place.rotation = (turn * place.rotation).normalize();
            }
            Handle::Size => {
                let old = size(&place);
                let new = old * to.length() / from.length().max(1e-6);
                place.scale *= new.clamp(*SIZES.start(), *SIZES.end()) / old;
            }
        }
        place
    }
}

/// Returns where an axis of the map points in the view.
fn direction(axis: usize) -> Vec3 {
    [Vec3::X, Vec3::NEG_Z, Vec3::Y][axis]
}

/// Returns where the handles of an object are, in meters with y up.
fn center(place: &Transform) -> Vec3 {
    lycan_recording::place(place.translation)
}

/// Sets how lines of handles look.
pub(crate) fn prepare(mut gizmos: ResMut<GizmoConfigStore>) {
    let (config, _) = gizmos.config_mut::<Lines>();
    config.line.width = 4.0;
    // Nothing covers them, because the picked object would.
    config.depth_bias = -1.0;
    config.render_layers = RenderLayers::layer(VIEW_LAYER);
}

/// Changes the picked object while the mouse drags one of its handles.
pub(crate) fn drag(
    mut touches: MessageReader<Touch>,
    camera: Single<(&Camera, &GlobalTransform), With<View>>,
    inspector: Res<Inspector>,
    mut handles: ResMut<Handles>,
    mut objects: ResMut<Objects>,
) {
    let (camera, eye) = *camera;
    let forward = *eye.forward();
    let ray = |place| camera.viewport_to_world(eye, place).ok();
    for touch in touches.read() {
        match *touch {
            Touch::Press { place, .. } => {
                // Another button ends what the first one does.
                if handles.held.take().is_some() {
                    objects.hold(false);
                }
                let held = handles.at(place).and_then(|handle| {
                    let object = inspector.picked()?;
                    let known = objects.place(object)?;
                    let from = handle.meet(ray(place)?, center(&known), forward)?;
                    Some(Held {
                        object,
                        handle,
                        place: known,
                        from,
                    })
                });
                handles.held = held;
            }
            Touch::Move(place) => {
                // Someone can pick something else with the keyboard meanwhile.
                let held = handles.held;
                let Some(held) = held.filter(|held| inspector.picked() == Some(held.object)) else {
                    continue;
                };
                let to =
                    ray(place).and_then(|ray| held.handle.meet(ray, center(&held.place), forward));
                if let Some(to) = to {
                    objects.hold(true);
                    objects.put(held.object, &held.follow(to));
                }
            }
            Touch::Release(_) if handles.held.take().is_some() => objects.hold(false),
            _ => {}
        }
    }
}

/// Draws the handles of the picked object, and notes where they are in the view.
#[expect(
    clippy::too_many_arguments,
    reason = "Bevy gives systems everything they use as a parameter"
)]
pub(crate) fn show(
    camera: Single<(&Camera, &GlobalTransform), With<View>>,
    inspector: Res<Inspector>,
    objects: Res<Objects>,
    settings: Res<Settings>,
    mouse: Res<Mouse>,
    painters: Query<(), With<Painter>>,
    mut handles: ResMut<Handles>,
    mut last: Local<Option<(Vec3, Option<Handle>)>>,
    mut stir: ResMut<Stir>,
    mut gizmos: Gizmos<Lines>,
) {
    let (camera, eye) = *camera;
    let is_shown = settings.has_map && painters.is_empty();
    let picked = inspector.picked().filter(|_| is_shown);
    let center = picked.and_then(|picked| Some(center(&objects.place(picked)?)));
    let on_screen = |place: Vec3| camera.world_to_viewport(eye, place).ok();
    let reach = center.and_then(|center| {
        let meter = on_screen(center + *eye.right())?.distance(on_screen(center)?);
        Some((center, RING / meter)).filter(|(_, reach)| reach.is_finite())
    });
    handles.lines.clear();
    let mut now = None;
    if let Some((center, reach)) = reach {
        for (handle, line) in all(center, reach, eye) {
            let line: Option<Vec<Vec2>> = line.into_iter().map(on_screen).collect();
            handles.lines.extend(line.map(|line| (handle, line)));
        }
        let active = handles.held.map(|held| held.handle);
        let active = active.or_else(|| handles.at(mouse.0?));
        for (handle, _) in &handles.lines {
            draw(*handle, active, center, reach, eye, &mut gizmos);
        }
        now = Some((center, active));
    }
    // Without this, a view that rests would keep the old ones.
    if std::mem::replace(&mut *last, now) != now {
        stir.0 = true;
    }
}

/// Returns the lines of all handles that the camera doesn't see from too steep an angle.
fn all(center: Vec3, reach: f32, eye: &GlobalTransform) -> Vec<(Handle, Vec<Vec3>)> {
    let ahead = (center - eye.translation()).normalize_or(*eye.forward());
    let mut all = Vec::new();
    for axis in 0..3 {
        let direction = direction(axis);
        let slope = ahead.dot(direction).abs();
        if slope < (1.0 - STEEP * STEEP).sqrt() {
            let ends = [SHAFT, ARROW].map(|part| center + direction * reach * part);
            all.push((Handle::Move(axis), ends.to_vec()));
        }
        if slope > STEEP {
            let side = direction.any_orthonormal_vector() * reach;
            let ring = (0..=PARTS).map(|part| {
                let angle = part as f32 / PARTS as f32 * std::f32::consts::TAU;
                center + Quat::from_axis_angle(direction, angle) * side
            });
            all.push((Handle::Turn(axis), ring.collect()));
        }
    }
    let half = eye.up() * reach * 0.05;
    let knob = knob(center, reach, eye);
    all.push((Handle::Size, vec![knob - half, knob + half]));
    all
}

/// Returns where the knob is, which stays up and to the right.
fn knob(center: Vec3, reach: f32, eye: &GlobalTransform) -> Vec3 {
    center + (*eye.up() + *eye.right()).normalize() * reach * KNOB
}

fn draw(
    handle: Handle,
    active: Option<Handle>,
    center: Vec3,
    reach: f32,
    eye: &GlobalTransform,
    gizmos: &mut Gizmos<Lines>,
) {
    let own = match handle {
        Handle::Move(axis) | Handle::Turn(axis) => AXES[axis].1,
        Handle::Size => CORAL,
    };
    let color = color(if active == Some(handle) { WHITE } else { own });
    match handle {
        Handle::Move(axis) => {
            let to = direction(axis) * reach;
            let tip = 0.2 * reach;
            gizmos
                .arrow(center, center + to * ARROW, color)
                .with_tip_length(tip);
            let place = Isometry3d::new(center + to * LETTER, eye.rotation());
            gizmos.text(place, AXES[axis].0, 0.3 * reach, Vec2::ZERO, color);
        }
        Handle::Turn(axis) => {
            let turn = Quat::from_rotation_arc(Vec3::Z, direction(axis));
            let ring = gizmos.circle(Isometry3d::new(center, turn), reach, color);
            drop(ring.resolution(PARTS));
        }
        Handle::Size => {
            // It is a filled square, unlike everything else.
            let place = Isometry3d::new(knob(center, reach, eye), eye.rotation());
            for part in [0.05, 0.1, 0.15, 0.2] {
                gizmos.rect(place, Vec2::splat(part * reach), color);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held(handle: Handle, from: Vec3) -> Held {
        let place = Transform {
            translation: vec3(100.0, 200.0, 300.0),
            scale: vec3(1.0, 2.0, 1.0),
            ..default()
        };
        Held {
            object: 0,
            handle,
            place,
            from: center(&place) + from,
        }
    }

    #[test]
    fn arrows_only_change_the_number_of_their_axis() {
        // North on the map is away from the viewer.
        let held = held(Handle::Move(1), Vec3::ZERO);
        let to = center(&held.place) + vec3(5.0, 7.0, -10.0 * METERS);
        let moved = held.follow(to).translation;
        assert!(moved.distance(vec3(100.0, 210.0, 300.0)) < 1e-3, "{moved}");
    }

    #[test]
    fn rings_turn_as_far_as_the_mouse_goes_around() {
        let held = held(Handle::Turn(2), Vec3::X);
        let to = center(&held.place) + Vec3::NEG_Z * 3.0;
        let turned = held.follow(to);
        // From east to north is a quarter to the left.
        assert!((super::super::angles(turned.rotation).y - 90.0).abs() < 1e-3);
        assert_eq!(turned.translation, held.place.translation);
    }

    #[test]
    fn the_knob_keeps_the_form_and_never_gets_to_nothing() {
        let held = held(Handle::Size, Vec3::X);
        let to = |away: f32| held.follow(center(&held.place) + Vec3::Y * away).scale;
        assert!(to(3.0).distance(vec3(3.0, 6.0, 3.0)) < 1e-3);
        assert!((to(0.0).y - SIZES.start()).abs() < 1e-4);
    }

    #[test]
    fn the_nearest_handle_is_taken() {
        let handles = Handles {
            lines: vec![
                (Handle::Move(0), vec![Vec2::ZERO, vec2(100.0, 0.0)]),
                (Handle::Turn(0), vec![vec2(0.0, 10.0), vec2(100.0, 10.0)]),
            ],
            held: None,
        };
        assert_eq!(handles.at(vec2(50.0, 4.0)), Some(Handle::Move(0)));
        assert_eq!(handles.at(vec2(50.0, 6.0)), Some(Handle::Turn(0)));
        assert_eq!(handles.at(vec2(50.0, 30.0)), None);
        assert_eq!(handles.at(vec2(120.0, 0.0)), None);
    }
}
