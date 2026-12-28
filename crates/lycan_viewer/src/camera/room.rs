//! Keeps the middle of the view free of cards.

use bevy::camera::{RenderTarget, SubCameraView};
use bevy::prelude::*;
use bevy::window::RequestRedraw;

use crate::view::View;

/// Is how long the view takes to move aside for a card, in seconds.
const ASIDE: f32 = 0.08;

/// Is the part of the view that no card covers, in pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Resource)]
pub(crate) struct Room(pub(crate) Rect);

/// Keeps the middle of the view in the middle of the part that no card covers.
pub(crate) fn make_room(
    room: Res<Room>,
    images: Res<Assets<Image>>,
    camera: Single<(&mut Camera, &RenderTarget), With<View>>,
    time: Res<Time<Real>>,
    mut last: Local<Option<Vec2>>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    let (mut camera, target) = camera.into_inner();
    let RenderTarget::Image(target) = target else {
        return;
    };
    let Some(image) = images.get(&target.handle) else {
        return;
    };
    let size = image.size().as_vec2() / target.scale_factor;
    let wanted = shift(room.0, size);
    let shift = match *last {
        Some(last) if last.distance(wanted) > 0.5 => {
            redraw.write(RequestRedraw);
            last.lerp(wanted, 1.0 - (-time.delta_secs() / ASIDE).exp())
        }
        _ => wanted,
    };
    *last = Some(shift);
    let view = SubCameraView {
        full_size: image.size(),
        offset: shift * target.scale_factor,
        size: image.size(),
    };
    if camera.sub_camera_view != Some(view) {
        camera.sub_camera_view = Some(view);
    }
}

/// Returns how far the picture moves so that its middle is in the middle of the free part.
pub(super) fn shift(room: Rect, size: Vec2) -> Vec2 {
    match room.is_empty() {
        true => Vec2::ZERO,
        false => size / 2.0 - room.center(),
    }
}
