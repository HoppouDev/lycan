//! Draws views that nobody sees, and measures how long the graphics card takes for them.
//!
//! Only the benchmarks in `benches/` use this.

mod crowd;
mod paper;

use std::collections::BTreeMap;
use std::fmt::Write;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use bevy::diagnostic::{Diagnostic, DiagnosticsStore};
use bevy::platform::time::Instant;
use bevy::prelude::*;
use bevy::render::diagnostic::RenderDiagnosticsPlugin;
use bevy::render::render_resource::PollType;
use bevy::render::renderer::RenderDevice;
use lycan_recording::Recording;
pub use lycan_render::Look;

pub use self::crowd::{CrowdScene, Motion, Quality};

use crate::camera::{BEAT, EYES, FOLLOW_DISTANCE, Move, Pilot, SIDE};
use crate::map::{Fitting, Reading, Taming};
use crate::opening::Open;
use crate::people::Crowd;
use crate::playback::Playback;
use crate::recording::{Opened, main_map};
pub use crate::settings::WeatherChoice;
use crate::settings::{Detail, Settings};
use crate::stage::Stage;
use crate::view::View;
use crate::viewer::ViewerPlugin;
use crate::workshop::{Built, Source};

/// Is the size of the view, which is a window that fills a common screen.
const VIEW: UVec2 = UVec2::new(2560, 1412);
/// Is how far away the camera is for [`Place::Far`], in meters.
const FAR: f32 = 60.0;
/// Is how far the camera turns with each frame in radians, which shows the same but is a movement.
const TURN: f32 = 1e-4;
/// Is how many frames pass until the time of one has come back from the graphics card.
const LATE: u32 = 3;
/// Is enough frames for a view to rest.
const SETTLED: u32 = 16;
/// Is enough frames for the shaders to be ready and the camera to stop.
const WARM_UP: u32 = 60;

/// Is where the camera stands.
#[derive(Clone, Copy, Debug)]
pub enum Place {
    /// Shows all of the map.
    Everything,
    /// Is 60 m away from someone.
    Far,
    /// Is as close as when the camera follows someone.
    Near,
    /// Looks out of the eyes of someone.
    Eyes,
    /// Looks up at the sky from there.
    Sky,
}

/// Is the view of a recording.
pub struct Scene {
    stage: Stage,
    /// Is where the camera is without its small movements.
    pose: Transform,
    is_turned: bool,
    /// Is when the last time of the graphics card was counted.
    seen: Instant,
    /// Is the sum of those times.
    taken: Duration,
    /// Has the same for each part of the frames, also of those that only lead to others.
    now: Costs,
    /// Has only that of the frames that were measured.
    costs: Costs,
}

/// Adds up what frames take, until someone asks for it.
#[derive(Debug, Default)]
struct Costs {
    frames: u32,
    /// Is the time of the processor.
    processor: Duration,
    /// Has the time of the graphics card for each pass.
    passes: BTreeMap<String, Duration>,
}

impl std::fmt::Debug for Scene {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Scene").finish_non_exhaustive()
    }
}

impl Scene {
    /// Opens the main map of a recording at its middle capture, and builds the finest voxels.
    #[must_use]
    pub fn new(recording: Recording) -> Self {
        let mut stage = Stage::new((ViewerPlugin { source: None }, RenderDiagnosticsPlugin));
        stage.resize(VIEW, 1.0);
        let world = stage.world();
        world.resource_mut::<Settings>().detail = Detail::Fine;
        let map = main_map(&recording);
        let source = Source::Map(PathBuf::new(), Arc::new(recording), map);
        world.write_message(Open(source));
        // Without a map there is nothing to wait for but the voxels.
        while !stage.world().contains_resource::<Built>()
            || stage.world().resource::<Reading>().is_going_on()
        {
            stage.update();
        }
        let world = stage.world();
        let Opened {
            recording, begin, ..
        } = world.resource::<Opened>();
        // Nobody may be there in the middle of the time, because recordings can have pauses.
        let (capture, _) = recording.capture(recording.len() / 2);
        let middle = capture.time().since(*begin);
        let mut playback = world.resource_mut::<Playback>();
        playback.pause();
        playback.moment = middle;
        let mut scene = Scene::of(stage);
        scene.draw(WARM_UP);
        // People need their wardrobe, which is only read once someone is there, and animals have others.
        while scene.stage.world().resource::<Fitting>().is_going_on()
            || scene.stage.world().resource::<Taming>().is_going_on()
        {
            scene.draw(1);
        }
        scene.draw(WARM_UP);
        scene
    }

    fn of(stage: Stage) -> Self {
        Scene {
            stage,
            pose: Transform::default(),
            is_turned: false,
            seen: Instant::now(),
            taken: Duration::ZERO,
            now: Costs::default(),
            costs: Costs::default(),
        }
    }

    /// Puts the camera somewhere.
    ///
    /// # Panics
    ///
    /// Panics when nobody is there at the middle capture, or without a camera.
    pub fn look(&mut self, look: Look, place: Place) {
        let world = self.stage.world();
        world.resource_mut::<Settings>().look = look;
        world.write_message(Move::Everything);
        self.draw(WARM_UP);
        let world = self.stage.world();
        let someone = *(world.resource::<Crowd>().people().first())
            .expect("someone should be there at the middle capture");
        let eyes = someone.place + Vec3::Y * EYES;
        let ahead = Quat::from_rotation_y(someone.yaw) * Vec3::X;
        let away = |distance: f32| {
            Transform::from_translation(eyes + SIDE.normalize() * distance)
                .looking_at(eyes, Vec3::Y)
        };
        let mut view = world.query_filtered::<&Transform, With<View>>();
        self.pose = match place {
            Place::Everything => *view.single(world).expect("the stage should have a camera"),
            Place::Far => away(FAR),
            Place::Near => away(FOLLOW_DISTANCE),
            Place::Eyes => Transform::from_translation(eyes).looking_to(ahead, Vec3::Y),
            Place::Sky => Transform::from_translation(eyes).looking_to(ahead + Vec3::Y, Vec3::Y),
        };
        *world.resource_mut::<Pilot>() = Pilot::default();
        self.move_camera(WARM_UP);
        self.costs = Costs::default();
    }

    /// Changes the weather, if the map of the recording has any.
    pub fn set_weather(&mut self, weather: WeatherChoice) {
        self.stage.world().resource_mut::<Settings>().weather = weather;
    }

    /// Draws frames in which the camera moves, and returns how long their voxels took.
    pub fn move_camera(&mut self, frames: u32) -> Duration {
        self.measure(frames, Self::turn)
    }

    /// Draws frames in which people walk on, and returns how long they took.
    pub fn move_people(&mut self, frames: u32) -> Duration {
        // The voxels have to be finished first, which does not happen again for people.
        self.settle();
        let start = self.stage.world().resource::<Playback>().moment;
        let taken = self.measure(frames, |scene| {
            scene.stage.world().resource_mut::<Playback>().moment += BEAT;
        });
        // All cases show the same moment.
        self.stage.world().resource_mut::<Playback>().moment = start;
        taken
    }

    /// Draws frames in which only water and wind move, and returns how long they took.
    pub fn move_map(&mut self, frames: u32) -> Duration {
        self.settle();
        self.measure(frames, |_| ())
    }

    /// Stops the camera, draws until nothing changes any more, and returns the time for the voxels.
    pub fn rest(&mut self) -> Duration {
        self.settle();
        self.taken = Duration::ZERO;
        self.turn();
        self.draw(1);
        self.settle();
        self.taken
    }

    /// Returns how long the parts of a frame took on average since the last call, as lines of text.
    ///
    /// Only frames that were measured count, and not those that only led to them.
    #[must_use]
    pub fn costs(&mut self) -> String {
        let costs = std::mem::take(&mut self.costs);
        let processor = costs.mean(costs.processor);
        format!("    {processor:6.3} ms processor{}", costs.passes())
    }

    /// Draws until the voxels are finished and the time of the last frame came in.
    fn settle(&mut self) {
        // With a map, the view never rests.
        for _ in 0..SETTLED {
            if !self.is_active() {
                break;
            }
            self.draw(1);
        }
        self.draw(LATE);
    }

    fn is_active(&mut self) -> bool {
        let world = self.stage.world();
        let mut view = world.query_filtered::<&Camera, With<View>>();
        view.single(world).is_ok_and(|camera| camera.is_active)
    }

    /// Turns the camera a tiny bit, and back the next time.
    fn turn(&mut self) {
        self.is_turned = !self.is_turned;
        let mut pose = self.pose;
        if self.is_turned {
            pose.rotate_local_y(TURN);
        }
        let world = self.stage.world();
        let mut view = world.query_filtered::<&mut Transform, With<View>>();
        for mut transform in view.iter_mut(world) {
            *transform = pose;
        }
    }

    /// Draws frames, and waits for each of them, because Bevy only keeps the times of the last one.
    fn draw(&mut self, frames: u32) {
        for _ in 0..frames {
            let start = Instant::now();
            // Each of these draws the view, and the camera never counts as slow.
            self.stage.pass(BEAT);
            self.now.processor += start.elapsed();
            self.now.frames += 1;
            let device = self.stage.world().resource::<RenderDevice>();
            // A card that stopped working also shows no times, which nobody would miss.
            let _ = device.poll(PollType::wait_indefinitely());
            self.count();
        }
    }

    /// Returns how long the graphics card took for this many frames that all have the same change.
    fn measure(&mut self, frames: u32, change: impl Fn(&mut Self)) -> Duration {
        for frame in 0..LATE + frames {
            if frame == LATE {
                // Times are late, so from here on they are of such frames and of no others.
                self.taken = Duration::ZERO;
                self.now = Costs::default();
            }
            change(self);
            self.draw(1);
        }
        self.costs.add(std::mem::take(&mut self.now));
        self.taken
    }

    /// Adds the times that came in since the last call.
    fn count(&mut self) {
        let seen = std::mem::replace(&mut self.seen, Instant::now());
        let is_ours = |diagnostic: &&Diagnostic| {
            // Parts of a pass have longer paths, and are in its time already.
            let parts: Vec<&str> = diagnostic.path().components().collect();
            matches!(parts[..], [_, _, "elapsed_gpu"])
        };
        let store = self.stage.world().resource::<DiagnosticsStore>();
        for pass in store.iter().filter(is_ours) {
            let new = pass.measurements().filter(|time| time.time > seen);
            let milliseconds: f64 = new.map(|time| time.value).sum();
            let time = Duration::from_secs_f64(milliseconds.max(0.0) / 1000.0);
            let name = pass.path().components().nth(1).unwrap_or_default();
            *self.now.passes.entry(name.to_owned()).or_default() += time;
            self.taken += time;
        }
    }
}

impl Costs {
    /// Returns a time for each frame, in milliseconds.
    fn mean(&self, time: Duration) -> f64 {
        time.as_secs_f64() * 1000.0 / f64::from(self.frames.max(1))
    }

    /// Returns a line of text for each pass, the longest first.
    fn passes(&self) -> String {
        let mut passes: Vec<_> = self.passes.iter().collect();
        passes.sort_by_key(|(_, time)| std::cmp::Reverse(**time));
        let mut text = String::new();
        for (name, time) in passes {
            // Writing into a text never fails.
            let _ = write!(text, "\n    {:6.3} ms {name}", self.mean(*time));
        }
        text
    }

    fn add(&mut self, other: Costs) {
        self.frames += other.frames;
        self.processor += other.processor;
        for (name, time) in other.passes {
            *self.passes.entry(name).or_default() += time;
        }
    }
}
