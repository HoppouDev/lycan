//! Lets a view that rests become smooth, and stops drawing it afterwards.

use std::time::Duration;

use bevy::anti_alias::smaa::Smaa;
use bevy::prelude::*;
use bevy::render::camera::TemporalJitter;
use bevy::window::RequestRedraw;
use lycan_render::{Backdrop, Halved, Look, Rays, Rest, shake};

use crate::settings::Settings;
use crate::view::View;

/// Is how long a frame may take in seconds before a moving camera gets half of the resolution.
///
/// It is more than [`BEAT`], also when the game keeps the graphics card busy.
const SLOW: f32 = 1.0 / 20.0;
/// Is how much a frame counts for whether a camera is slow, so that single ones don't matter.
const PACE: f32 = 0.1;
/// Is less than the time between two frames, also on fast screens.
const SOON: Duration = Duration::from_millis(5);

/// Is the time between two pictures of a map on its beat, which are 30 in a second.
pub(crate) const BEAT: Duration = Duration::from_nanos(1_000_000_000 / 30);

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
    /// Is set while the view is drawn on the steady beat of a map.
    pub(crate) has_beat: bool,
}

impl Motion {
    /// Returns the time between two pictures of a view with a map, which is twice as long while calm.
    fn beat(&self) -> Duration {
        if self.is_calm { 2 * BEAT } else { BEAT }
    }

    /// Returns how much time the next picture has.
    pub(crate) fn wait(&self) -> Duration {
        // Nobody looks closely at a calm program, so only its beat counts.
        let next = self.next.filter(|_| self.has_beat || !self.is_calm);
        next.unwrap_or(Duration::MAX).min(self.beat())
    }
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

/// Draws a view with a map with every refresh of the screen, and any other until it rests.
///
/// `Settings::is_steady` draws a map on a beat instead, unless the camera moves.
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
            &Backdrop,
            (Entity, Has<Smaa>),
        ),
        With<View>,
    >,
    (time, settings): (Res<Time<Real>>, Res<Settings>),
    mut pace: Local<Pace>,
    mut stir: ResMut<Stir>,
    (mut motion, mut due): (ResMut<Motion>, Local<Duration>),
    mut last: Local<Seen>,
    (mut commands, mut redraw): (Commands, MessageWriter<RequestRedraw>),
) {
    let (
        mut camera,
        rays,
        mut rest,
        mut jitter,
        transform,
        look,
        mut halved,
        backdrop,
        (view, has_smaa),
    ) = camera.into_inner();
    let has_map = backdrop.version() > 0;
    let people = motion.next;
    let seen = Seen::new(&camera, transform, rays, *look, backdrop);
    let is_free = !motion.is_calm && (*last != seen || !settings.is_steady);
    motion.has_beat = has_map && !is_free;
    if has_map {
        let now = time.elapsed();
        let is_due = *due <= now + SOON || last.size != seen.size;
        if is_free {
            *due = now + BEAT;
        } else if is_due {
            // Being late once must not slow it down, but nothing catches up after a pause.
            *due = (*due + motion.beat()).max(now);
        }
        motion.next = Some(due.saturating_sub(now));
        redraw.write(RequestRedraw);
        if !is_due && !is_free {
            camera.is_active = false;
            return;
        }
    }
    let is_stirred = std::mem::take(&mut stir.bypass_change_detection().0);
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
    rest.is_live = has_map;
    // The map is smooth by itself, and another average would take rain away.
    let left = match is_different || rest.is_live || people.is_some() {
        true => rest.start_over(),
        false => rest.go_on(),
    };
    let needs_voxels = rest.needs_map;
    rest.needs_map |= is_moved || rest.is_live;
    let is_active = is_different || rest.is_live || needs_voxels || people.is_none() && left > 0;
    if camera.is_active != is_active {
        camera.is_active = is_active;
    }
    // Averaging smooths edges better, but only once nothing moves.
    let is_single = rest.frame == 0;
    match is_single {
        true if !has_smaa => drop(commands.entity(view).insert(Smaa::default())),
        false if has_smaa => drop(commands.entity(view).remove::<Smaa>()),
        _ => {}
    }
    if is_active {
        jitter.offset = shake(rest.frame, camera.clip_from_view());
    }
    // The next frame may be the same as this one when people are slow or far away.
    let is_due = people.is_some_and(|next| next < SOON);
    if is_due || is_active && (is_new || was_halved || needs_voxels || people.is_none()) {
        redraw.write(RequestRedraw);
    }
}

#[cfg(test)]
mod tests {

    use super::*;

    #[test]
    fn only_a_camera_that_stays_slow_loses_resolution() {
        let mut pace = Pace::default();
        let hiccups = (0..600).map(|frame| {
            if frame % 60 == 0 {
                0.2
            } else {
                BEAT.as_secs_f32()
            }
        });
        assert!(hiccups.into_iter().all(|seconds| !pace.is_slow(seconds)));
        assert!((0..30).any(|_| pace.is_slow(0.06)));
        // It stays so for as long as the camera moves.
        assert!((0..100).all(|_| pace.is_slow(0.001)));
    }

    #[test]
    fn a_calm_program_waits_twice_as_long() {
        let soon = Duration::from_millis(7);
        let wait = |is_calm, has_beat, next| {
            let motion = Motion {
                next,
                is_calm,
                has_beat,
            };
            motion.wait()
        };
        assert_eq!(wait(false, false, None), BEAT);
        assert_eq!(wait(true, false, None), 2 * BEAT);
        // People may need a picture sooner, but not from a calm program.
        assert_eq!(wait(false, false, Some(soon)), soon);
        assert_eq!(wait(true, false, Some(soon)), 2 * BEAT);
        // A map always says when it is due.
        assert_eq!(wait(true, true, Some(soon)), soon);
    }
}
