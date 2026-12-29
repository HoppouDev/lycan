//! Lets a view that rests become smooth, and stops drawing it afterwards.

use std::time::Duration;

use bevy::anti_alias::fxaa::Fxaa;
use bevy::prelude::*;
use bevy::render::camera::TemporalJitter;
use bevy::window::RequestRedraw;
use lycan_render::{Backdrop, Cast, Halved, Look, Rays, Rest, shake};

use crate::view::View;
use crate::weather::Outlook;

/// Is how long a frame may take in seconds before a moving camera gets half of the resolution.
///
/// It is more than a screen with 60 Hz takes, also when the game keeps the graphics card busy.
const SLOW: f32 = 1.0 / 40.0;
/// Is how much a frame counts for whether a camera is slow, so that single ones don't matter.
const PACE: f32 = 0.1;
/// Is less than the time between two frames, also on fast screens.
const SOON: Duration = Duration::from_millis(5);

/// Tells that something in the view changed, so that averaging has to start over.
#[derive(Debug, Default, Resource)]
pub(crate) struct Stir(pub(crate) bool);

/// Tells how soon the next picture is worth drawing.
#[derive(Debug, Default, Resource)]
pub(crate) struct Motion {
    /// Is how long it takes until anyone has moved far enough to see it, while people move at all.
    pub(crate) next: Option<Duration>,
    /// Is set while the program draws less often than it could.
    pub(crate) is_calm: bool,
    /// Says whether the window has the focus, without which the map stands still.
    pub(crate) has_focus: bool,
}

/// Is how fast the view is drawn while the camera moves.
#[derive(Debug, Default)]
pub(crate) struct Pace {
    /// Is how long the last frames took in seconds.
    average: f32,
    is_slow: bool,
}

impl Pace {
    /// Counts a frame that took this many seconds, and returns whether the camera is slow.
    ///
    /// Once it is, it stays so until it rests, because the resolution must not flicker.
    fn is_slow(&mut self, seconds: f32) -> bool {
        // A single hiccup would otherwise outweigh all other frames.
        let seconds = seconds.min(2.0 * SLOW);
        self.average += (seconds - self.average) * PACE;
        self.is_slow |= self.average > SLOW;
        self.is_slow
    }
}

/// Is what a view looked like in the last frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Seen {
    eye: Mat4,
    clip: Mat4,
    size: UVec2,
    rays: [f32; 6],
    look: Look,
    /// Is 0 without a map.
    map: u32,
}

impl Seen {
    fn new(
        camera: &Camera,
        transform: &GlobalTransform,
        rays: &Rays,
        look: Look,
        backdrop: &Backdrop,
    ) -> Self {
        Seen {
            eye: transform.to_matrix(),
            clip: camera.clip_from_view(),
            size: camera.physical_target_size().unwrap_or_default(),
            rays: [
                rays.least, rays.cold, rays.hot, rays.fog, rays.voxel, rays.low.x,
            ],
            look,
            map: backdrop.version(),
        }
    }
}

/// Averages a view that rests, and stops drawing it when it can't get any smoother.
pub(crate) fn rest(
    camera: Single<
        (
            &mut Camera,
            &Rays,
            &mut Rest,
            &mut TemporalJitter,
            &GlobalTransform,
            &Look,
            &mut Halved,
            &mut Fxaa,
            &Backdrop,
        ),
        With<View>,
    >,
    time: Res<Time<Real>>,
    mut pace: Local<Pace>,
    mut stir: ResMut<Stir>,
    (motion, outlook, cast): (Res<Motion>, Res<Outlook>, Res<Cast>),
    mut last: Local<Seen>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    let (mut camera, rays, mut rest, mut jitter, transform, look, mut halved, mut edges, backdrop) =
        camera.into_inner();
    let seen = Seen::new(&camera, transform, rays, *look, backdrop);
    let is_stirred = std::mem::take(&mut stir.bypass_change_detection().0) || cast.is_changed();
    let is_new = std::mem::replace(&mut *last, seen) != seen;
    if !is_new {
        *pace = Pace::default();
    }
    // Time only tells how fast the view is while the camera moves and nothing waits on purpose.
    let is_paced = is_new && rest.frame == 0 && !motion.is_calm;
    let is_slow = is_paced && pace.is_slow(time.delta_secs());
    let half = seen.size.map(|side| side.div_ceil(2));
    let was_halved = halved.now.is_some();
    let next = is_slow.then_some(half);
    let is_resized = halved.now != next;
    halved.set_if_neq(Halved { next, ..*halved });
    // A halved frame can't be averaged with others, and neither can people who move.
    let is_moved = is_new || was_halved || is_resized;
    let is_different = is_moved || is_stirred;
    let is_live = motion.has_focus || outlook.is_changing();
    rest.is_live = is_live && backdrop.version() > 0;
    // One more picture of the map ends the shadows of people, who go on without them.
    let had_shadows = std::mem::replace(&mut rest.has_shadows, is_live);
    let loses_shadows = had_shadows && !is_live;
    let left = match is_different || motion.next.is_some() {
        true => rest.start_over(),
        false => rest.go_on(),
    };
    let needs_voxels = rest.needs_map;
    rest.needs_map |= is_moved || rest.is_live || loses_shadows;
    let is_active = is_different
        || loses_shadows
        || rest.is_live
        || needs_voxels
        || motion.next.is_none() && left > 0;
    if camera.is_active != is_active {
        camera.is_active = is_active;
    }
    // Averaging smooths edges better, but only once nothing moves.
    let is_single = rest.frame == 0;
    if edges.enabled != is_single {
        edges.enabled = is_single;
    }
    if is_active {
        jitter.offset = shake(rest.frame, camera.clip_from_view());
    }
    // The next frame may be the same as this one when people are slow or far away.
    let is_due = motion.next.is_some_and(|next| next < SOON);
    if is_due
        || rest.is_live
        || is_active && (is_new || was_halved || needs_voxels || motion.next.is_none())
    {
        redraw.write(RequestRedraw);
    }
}

#[cfg(test)]
mod tests {

    use super::*;

    #[test]
    fn only_a_camera_that_stays_slow_loses_resolution() {
        let mut pace = Pace::default();
        let hiccups = (0..600).map(|frame| if frame % 60 == 0 { 0.2 } else { 0.017 });
        assert!(hiccups.into_iter().all(|seconds| !pace.is_slow(seconds)));
        assert!((0..30).any(|_| pace.is_slow(0.033)));
        // It stays so for as long as the camera moves.
        assert!((0..100).all(|_| pace.is_slow(0.001)));
    }
}
