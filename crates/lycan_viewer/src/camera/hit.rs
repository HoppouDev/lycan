//! Finds what the camera looks at.

use std::time::Duration;

use bevy::camera_controller::pan_orbit_camera::prelude::*;
use bevy::ecs::change_detection::Tick;
use bevy::math::DVec3;
use bevy::prelude::*;
use bevy::window::RequestRedraw;
use lycan_render::{Backdrop, Rays, Terrain};

use crate::settings::{Settings, Viewpoint};
use crate::view::View;
use crate::workshop::Built;

/// Is how far away the middle of the view is in meters.
#[derive(Debug, Default, Resource)]
pub(crate) struct Middle(pub(crate) f32);

/// Is how long the distance to the middle stays at least while the camera moves.
const PAUSE: Duration = Duration::from_millis(100);

/// Returns the smaller distance of two things that a ray may have hit.
fn nearest(one: Option<f32>, other: Option<f32>) -> Option<f32> {
    one.into_iter().chain(other).min_by(f32::total_cmp)
}

/// Returns how far away the middle of the view is, or nothing while voxels are being written.
pub(super) fn middle(
    built: Option<&Built>,
    terrain: &mut Terrain,
    transform: &Transform,
    controller: &PanOrbitCamera,
    rays: &Rays,
) -> Option<f32> {
    let (eye, forward) = (transform.translation, transform.forward());
    let voxels = match built.and_then(|built| built.voxels.upgrade()) {
        Some(voxels) => (voxels.try_read().ok()?).hit(eye, *forward, rays.least),
        None => None,
    };
    let hit = nearest(voxels, terrain.hit(Ray3d::new(eye, forward)));
    // Without anything there, it is as far away as what the camera turns around.
    Some(hit.unwrap_or(controller.last_anchor_depth().abs() as f32))
}

/// Keeps [`Middle`] up to date, except while the view is out of someone's eyes.
#[expect(
    clippy::too_many_arguments,
    reason = "Bevy gives systems everything they use as a parameter"
)]
pub(crate) fn measure(
    camera: Single<(&Transform, &PanOrbitCamera, &Rays, &Backdrop), With<View>>,
    built: Option<Res<Built>>,
    settings: Res<Settings>,
    mut terrain: Terrain,
    mut distance: ResMut<Middle>,
    time: Res<Time<Real>>,
    mut last: Local<Option<(Transform, f64, f32, u32, Option<Tick>)>>,
    mut next: Local<Duration>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    let (transform, controller, rays, backdrop) = *camera;
    let seen = Some((
        *transform,
        controller.last_anchor_depth(),
        rays.least,
        backdrop.version(),
        built.as_ref().map(DetectChanges::last_changed),
    ));
    // This looks through the whole map, which takes too long for every frame.
    if settings.viewpoint == Viewpoint::Eyes || *last == seen {
        return;
    }
    // Nobody reads a number that changes faster.
    if time.elapsed() < *next {
        redraw.write(RequestRedraw);
        return;
    }
    *next = time.elapsed() + PAUSE;
    // While voxels are being written, the last distance is good enough.
    if let Some(new) = middle(built.as_deref(), &mut terrain, transform, controller, rays) {
        (distance.0, *last) = (new, seen);
    }
}

/// Returns the point under the mouse as the camera sees it.
///
/// It is as far away as the voxels or the map there, or else as the last such point.
pub(super) fn anchor(
    mouse: Vec2,
    (camera, transform, controller): (&Camera, &GlobalTransform, &PanOrbitCamera),
    rays: &Rays,
    built: Option<&Built>,
    terrain: &mut Terrain,
) -> Option<DVec3> {
    let ray = camera.viewport_to_world(transform, mouse).ok()?;
    let voxels = built.and_then(|built| built.voxels.upgrade());
    let voxels = voxels.as_ref().and_then(|voxels| voxels.try_read().ok());
    let hit = voxels.and_then(|voxels| voxels.hit(ray.origin, *ray.direction, rays.least));
    let hit = nearest(hit, terrain.hit(ray));
    let to_view = transform.affine().inverse();
    let origin = to_view.transform_point3(ray.origin).as_dvec3();
    let direction = to_view.transform_vector3(*ray.direction).as_dvec3();
    let distance = match hit {
        Some(distance) => f64::from(distance),
        None => (controller.last_anchor_depth() - origin.z) / direction.z,
    };
    Some(origin + direction * distance)
}
