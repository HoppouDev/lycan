//! Has what the camera and everything that it shows share.

use bevy::prelude::*;

/// Has everything that is in the view.
pub(crate) const VIEW_LAYER: usize = 1;

/// Is how far the view reaches up at a distance of 1, which makes it 90° wide with 16:9.
///
/// As in most games, a wider window shows more at its sides, and not less above.
pub(crate) const REACH: f32 = 9.0 / 16.0;

/// Is the camera that the user moves.
#[derive(Component, Debug)]
pub(crate) struct View;

/// Returns how many meters a camera in 3D sees from top to bottom at a distance.
pub(crate) fn span(distance: f32) -> f32 {
    2.0 * distance * REACH
}

/// Returns the projection of a camera in 3D.
pub(crate) fn deep() -> Projection {
    Projection::Perspective(PerspectiveProjection {
        fov: 2.0 * REACH.atan(),
        ..default()
    })
}

/// Returns whether a camera has no perspective.
pub(crate) fn is_flat(camera: &Camera) -> bool {
    camera.clip_from_view().w_axis.w == 1.0
}

/// Returns how many meters the view shows from top to bottom, for what is this far away.
pub(crate) fn height(camera: &Camera, distance: f32) -> f32 {
    let far = if is_flat(camera) { 1.0 } else { distance };
    2.0 * far / camera.clip_from_view().y_axis.y
}
