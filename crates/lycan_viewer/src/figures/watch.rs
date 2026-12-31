//! Finds out when people moved so far that the view has to change.

use std::time::Duration;

use bevy::prelude::*;

use super::{HEIGHT, RADIUS};
use crate::camera::{Motion, Stir};
use crate::people::Crowd;
use crate::playback::{Playback, Someone};
use crate::settings::Settings;
use crate::view::View;

/// Is how far someone moves in pixels until it can be seen, as names only move by whole ones.
const SEEN: f32 = 0.5;
/// Is how far the visor of a figure is from its middle, in meters.
const VISOR: f32 = 1.5 * RADIUS;
/// Is how long people have to stand still until the view waits for nobody any more.
const CALM: Duration = Duration::from_millis(500);

/// Is what the last picture shows.
#[derive(Default)]
pub(crate) struct Drawn {
    people: Vec<Someone>,
    /// Is when it was drawn.
    at: Duration,
    /// Is when anyone moved the last time.
    moved: Duration,
}

/// Returns how many pixels someone moved on a picture with this height.
fn shift(clip: Mat4, height: f32, from: &Someone, to: &Someone) -> f32 {
    let middle = clip * (to.place + Vec3::Y * HEIGHT / 2.0).extend(1.0);
    // A meter has this many pixels there, with and without perspective.
    let scale = clip.row(1).truncate().length() * height / 2.0 / middle.w.max(RADIUS);
    let edge = 1.0 + HEIGHT * scale / height * 2.0;
    let is_in_view =
        middle.w > -HEIGHT && middle.xy().abs().max_element() <= edge * middle.w.max(RADIUS);
    match is_in_view {
        true => scale * (from.place.distance(to.place) + VISOR * (to.yaw - from.yaw).abs()),
        false => 0.0,
    }
}

/// Finds out whether people moved so far that the view has to change, and when they will have.
#[expect(
    clippy::too_many_arguments,
    reason = "Bevy gives systems everything they use as a parameter"
)]
pub(crate) fn watch(
    crowd: Res<Crowd>,
    playback: Res<Playback>,
    time: Res<Time<Real>>,
    settings: Res<Settings>,
    camera: Single<(&Camera, &GlobalTransform), With<View>>,
    mut drawn: Local<Drawn>,
    mut stir: ResMut<Stir>,
    mut motion: ResMut<Motion>,
) {
    if !settings.has_people && !settings.has_trails {
        motion.next = None;
        return;
    }
    let now = time.elapsed();
    if crowd.is_changed() {
        drawn.moved = now;
    }
    if !playback.is_playing || now - drawn.moved > CALM {
        motion.next = None;
        stir.0 |= crowd.is_changed();
        return;
    }
    let (camera, transform) = *camera;
    let clip = camera.clip_from_view() * transform.to_matrix().inverse();
    let height = camera.physical_target_size().unwrap_or_default().y as f32;
    let is_same = drawn.people.len() == crowd.people().len();
    let mut pairs = drawn.people.iter().zip(crowd.people());
    let shift = pairs.try_fold(0.0_f32, |most, (from, to)| {
        (is_same && from.player == to.player).then(|| most.max(shift(clip, height, from, to)))
    });
    let shift = shift.filter(|_| is_same).unwrap_or(f32::INFINITY);
    let passed = now - drawn.at;
    // Everyone goes on as fast as since the last picture.
    let whole = passed.as_secs_f32() * SEEN / shift.max(f32::MIN_POSITIVE);
    let whole = Duration::try_from_secs_f32(whole).unwrap_or(Duration::MAX);
    if shift >= SEEN {
        stir.0 = true;
        (drawn.people, drawn.at) = (crowd.people().to_vec(), now);
        motion.next = Some(whole);
    } else {
        motion.next = Some(whole.saturating_sub(passed));
    }
}

#[cfg(test)]
mod tests {
    use bevy::camera::CameraProjection;
    use lycan_recording::PlayerId;

    use super::*;

    #[test]
    fn only_people_in_the_view_who_move_far_enough_count() {
        let someone = |place| Someone {
            player: PlayerId::YOU,
            place,
            yaw: 0.0,
            tilt: Vec2::ZERO,
        };
        // The camera is at the origin and looks along -z.
        let perspective = PerspectiveProjection::default().get_clip_from_view();
        let mut above = OrthographicProjection::default_3d();
        // This shows 100 m.
        above.update(100.0, 100.0);
        let above = above.get_clip_from_view();
        let step = Vec3::X * 0.1;
        let moved = |clip, place| shift(clip, 1000.0, &someone(place), &someone(place + step));
        let (near, far) = (Vec3::NEG_Z * 10.0, Vec3::NEG_Z * 1000.0);
        assert!(moved(perspective, near) > SEEN);
        assert!(moved(perspective, far) < SEEN);
        assert!((moved(above, Vec3::NEG_Z * 10.0) - 1.0).abs() < 1e-3);
        for hidden in [Vec3::Z * 10.0, vec3(100.0, 0.0, -10.0)] {
            assert_eq!(moved(perspective, hidden), 0.0);
        }
        // Someone at the camera fills the view.
        assert!(moved(perspective, Vec3::NEG_Y * HEIGHT / 2.0) > SEEN);
        let still = someone(near);
        assert_eq!(shift(perspective, 1000.0, &still, &still), 0.0);
    }
}
