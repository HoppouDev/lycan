//! Finds what the camera looks at.

use bevy::camera_controller::pan_orbit_camera::prelude::*;
use bevy::math::DVec3;
use bevy::prelude::*;
use lycan_render::{Rays, Terrain};

use crate::workshop::Built;

/// Returns the smaller distance of two things that a ray may have hit.
fn nearest(one: Option<f32>, other: Option<f32>) -> Option<f32> {
    one.into_iter().chain(other).min_by(f32::total_cmp)
}

/// Returns how far away the middle of the view is, or nothing while voxels are being written.
pub(crate) fn middle(
    built: Option<&Built>,
    terrain: &mut Terrain,
    transform: &Transform,
    controller: &PanOrbitCamera,
    rays: &Rays,
) -> Option<f32> {
    let (eye, forward) = (transform.translation, transform.forward());
    let voxels = match built {
        Some(built) => (built.voxels.try_read().ok()?).hit(eye, *forward, rays.least),
        None => None,
    };
    let hit = nearest(voxels, terrain.hit(Ray3d::new(eye, forward)));
    // Without anything there, it is as far away as what the camera turns around.
    Some(hit.unwrap_or(controller.last_anchor_depth().abs() as f32))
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
    let voxels = built.and_then(|built| built.voxels.try_read().ok());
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
