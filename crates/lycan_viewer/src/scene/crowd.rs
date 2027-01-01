//! Draws many people together with the window, as the program does.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use bevy::camera::RenderTarget;
use bevy::ecs::change_detection::DetectChangesMut;
use bevy::prelude::*;
use bevy::render::diagnostic::RenderDiagnosticsPlugin;
use bevy::render::render_resource::PollType;
use bevy::render::renderer::{RenderAdapter, RenderDevice};
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use lycan_recording::Stored;
use lycan_render::{Land, Shadows};

use super::Scene;
use super::paper::Printed;
use crate::camera::{EYES, Pilot};
use crate::interface::parts;
use crate::map::{Fitting, Reading, Taming};
use crate::opening::Open;
use crate::people::Crowd;
use crate::playback::Playback;
use crate::recording::{Opened, main_map};
use crate::settings::{Resolution, Settings, TextureQuality, WeatherChoice};
use crate::stage::Stage;
use crate::view::View;
use crate::viewer::ViewerPlugin;
use crate::workshop::{Built, Source};

/// Is the time that passes in a frame.
const FRAME: Duration = Duration::from_nanos(1_000_000_000 / 60);
/// Is the moment at which each case begins, when everybody has been there for a while.
const START: Duration = Duration::from_secs(20);
/// Is after how many frames the running game would have a new recording.
const NEWS: u32 = 30;
/// Is enough frames for the camera to stop and for everything new to be drawn.
const WARM_UP: u32 = 20;
/// Is how many frames pass until a picture has come back from the graphics card.
const LATE: u32 = 8;
/// Is how far a camera that turns gets in a frame, in radians.
const TURN: f32 = 0.005;
/// Is how far apart people are that stand together, in meters.
const TOGETHER: f32 = 15.0;
/// Is where the camera is, seen from the head of whoever is in the middle.
const ASIDE: Vec3 = vec3(9.0, 5.0, 12.0);

/// Is how good everything looks.
#[derive(Clone, Copy, Debug)]
pub enum Quality {
    /// Is the lowest one, and also draws only a quarter of all pixels.
    Smallest,
    /// Has everything off that a weak graphics card can do without.
    Lowest,
    /// Is what the program starts with.
    Default,
}

/// Is what the camera does.
#[derive(Clone, Copy, Debug)]
pub enum Motion {
    /// Stays where it is.
    Rests,
    /// Turns around on the spot.
    Turns,
}

/// Is the view of a recording with the window in front of it.
pub struct CrowdScene {
    scene: Scene,
    printed: Printed,
    camera: Motion,
    /// Is where the camera stands at the beginning of each case.
    home: Transform,
    /// Counts the frames since the last case began.
    frame: u32,
    times: Times,
}

/// Has how long each frame took.
#[derive(Default)]
struct Times {
    world: Vec<Duration>,
    window: Vec<Duration>,
    /// Is how long the graphics card took for the view, and for the window.
    view: Vec<Duration>,
    cards: Vec<Duration>,
}

/// Returns the time of a usual frame and that of a slow one, as a line of text.
///
/// Averages would depend on the few frames in which the computer did something else.
fn usual(mut times: Vec<Duration>, name: &str) -> String {
    times.sort_unstable();
    let at = |share: f32| {
        let index = (times.len() as f32 * share) as usize;
        times
            .get(index)
            .map_or(0.0, |time| time.as_secs_f64() * 1000.0)
    };
    let (usual, slow) = (at(0.5), at(0.95));
    format!("    {usual:6.3} ms {name}, {slow:.3} ms in slow frames\n")
}

impl std::fmt::Debug for CrowdScene {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CrowdScene").finish_non_exhaustive()
    }
}

impl CrowdScene {
    /// Opens a recording from the disk in a window of this size.
    ///
    /// # Panics
    ///
    /// Panics when the recording can't be read.
    #[must_use]
    pub fn open(path: &Path, size: UVec2) -> Self {
        let stored = Stored::open(path).expect("the recording should be readable");
        let recording = stored.recording().expect("the recording should be whole");
        let mut stage = Stage::new((ViewerPlugin { source: None }, RenderDiagnosticsPlugin));
        let printed = Printed::new(stage.graphics(), size);
        parts::add(stage.app(), &printed.window);
        stage.resize(size, 1.0);
        let map = main_map(&recording);
        let world = stage.world();
        let mut settings = world.resource_mut::<Settings>();
        settings.weather = WeatherChoice::Clear;
        settings.has_voxels = false;
        world.resource_mut::<Playback>().pause();
        world.write_message(Open(Source::Map(path.to_owned(), Arc::new(recording), map)));
        while !stage.world().contains_resource::<Opened>()
            || !stage.world().resource::<Land>().is_there()
        {
            stage.update();
            thread::sleep(Duration::from_millis(1));
        }
        CrowdScene {
            scene: Scene::of(stage),
            printed,
            camera: Motion::Rests,
            home: Transform::default(),
            frame: 0,
            times: Times::default(),
        }
    }

    /// Returns the name of the graphics card.
    #[must_use]
    pub fn card(&mut self) -> String {
        let adapter = self.scene.stage.world().resource::<RenderAdapter>();
        adapter.get_info().name
    }

    /// Starts over with other settings, and waits until everything is there.
    pub fn look(&mut self, quality: Quality, camera: Motion, has_voxels: bool) {
        let world = self.scene.stage.world();
        let mut settings = world.resource_mut::<Settings>();
        let normal = Settings::default();
        settings.has_voxels = has_voxels;
        (settings.textures, settings.shadows) = match quality {
            Quality::Lowest | Quality::Smallest => (TextureQuality::Low, Shadows::Low),
            Quality::Default => (normal.textures, normal.shadows),
        };
        settings.resolution = match quality {
            Quality::Smallest => Resolution::Half,
            Quality::Lowest | Quality::Default => Resolution::Full,
        };
        let is_normal = matches!(quality, Quality::Default);
        settings.has_trails = is_normal && normal.has_trails;
        settings.has_mist = is_normal && normal.has_mist;
        settings.has_smooth_edges = is_normal && normal.has_smooth_edges;
        world.resource_mut::<Playback>().moment = START;
        self.camera = Motion::Rests;
        self.draw(WARM_UP);
        self.stand();
        while self.waits(has_voxels) {
            self.draw(1);
        }
        self.camera = camera;
        self.scene.stage.world().resource_mut::<Playback>().moment = START;
        self.frame = 0;
        // Shaders compile in threads, and their time must not count.
        for _ in 0..WARM_UP {
            self.draw(1);
            thread::sleep(Duration::from_millis(5));
        }
        self.scene.now = super::Costs::default();
        self.times = Times::default();
    }

    /// Returns whether a thread still makes something that belongs into the view.
    fn waits(&mut self, has_voxels: bool) -> bool {
        let world = self.scene.stage.world();
        world.resource::<Reading>().is_going_on()
            || world.resource::<Fitting>().is_going_on()
            || world.resource::<Taming>().is_going_on()
            || has_voxels && !world.contains_resource::<Built>()
    }

    /// Puts the camera beside whoever has the most people around them.
    fn stand(&mut self) {
        let world = self.scene.stage.world();
        let people = world.resource::<Crowd>().people();
        let around = |place: Vec3| {
            let near = people
                .iter()
                .filter(|one| one.place.distance(place) < TOGETHER);
            near.count()
        };
        let middle = people.iter().max_by_key(|one| around(one.place));
        let eyes = middle.expect("someone should be there").place + Vec3::Y * EYES;
        self.home = Transform::from_translation(eyes + ASIDE).looking_at(eyes, Vec3::Y);
        self.scene.pose = self.home;
    }

    /// Lets time go on for this many frames, and returns how long the graphics card took.
    pub fn play(&mut self, frames: u32) -> Duration {
        let before = self.times.view.len();
        self.draw(frames);
        let times = [&self.times.view, &self.times.cards];
        times.into_iter().flat_map(|times| &times[before..]).sum()
    }

    fn draw(&mut self, frames: u32) {
        for _ in 0..frames {
            self.frame += 1;
            if matches!(self.camera, Motion::Turns) {
                self.scene.pose.rotate_y(TURN);
            }
            let pose = self.scene.pose;
            let world = self.scene.stage.world();
            *world.resource_mut::<Pilot>() = Pilot::default();
            let mut view = world.query_filtered::<&mut Transform, With<View>>();
            for mut transform in view.iter_mut(world) {
                *transform = pose;
            }
            world.resource_mut::<Playback>().moment += FRAME;
            if self.frame.is_multiple_of(NEWS) {
                world.resource_mut::<Opened>().set_changed();
            }
            let start = Instant::now();
            self.scene.stage.pass(FRAME);
            self.times.world.push(start.elapsed());
            let waited = self.wait();
            self.times.view.push(waited);
            self.scene.now.frames += 1;
            self.scene.count();
            if let Some(picture) = self.scene.stage.picture() {
                self.printed.window.set_view(picture);
            }
            let start = Instant::now();
            self.printed.draw();
            self.times.window.push(start.elapsed());
            let waited = self.wait();
            self.times.cards.push(waited);
        }
    }

    /// Waits for the graphics card, and returns how long that took.
    fn wait(&mut self) -> Duration {
        let start = Instant::now();
        let device = self.scene.stage.world().resource::<RenderDevice>();
        // A card that stopped working also shows no times, which nobody would miss.
        let _ = device.poll(PollType::wait_indefinitely());
        start.elapsed()
    }

    /// Returns how long frames took since the case began, and each pass on average, as lines of text.
    #[must_use]
    pub fn costs(&mut self) -> String {
        let times = std::mem::take(&mut self.times);
        let costs = std::mem::take(&mut self.scene.now);
        let mut text = usual(times.world, "processor for the world");
        text += &usual(times.window, "processor for the window");
        text += &usual(times.view, "card for the view");
        text += &usual(times.cards, "card for the window");
        text + costs.passes().trim_start_matches('\n')
    }

    /// Saves the view at the moment at which each case begins.
    ///
    /// # Panics
    ///
    /// Panics without a camera.
    pub fn save(&mut self, path: PathBuf) {
        self.camera = Motion::Rests;
        self.scene.pose = self.home;
        self.scene.stage.world().resource_mut::<Playback>().moment = START;
        self.draw(WARM_UP);
        let world = self.scene.stage.world();
        let mut view = world.query_filtered::<&RenderTarget, With<View>>();
        let target = view.single(world).expect("the stage should have a camera");
        if let RenderTarget::Image(image) = target.clone() {
            world
                .spawn(Screenshot::image(image.handle))
                .observe(save_to_disk(path));
        }
        // The picture comes back from the graphics card a few frames later.
        self.draw(LATE);
    }
}
