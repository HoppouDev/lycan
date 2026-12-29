//! Runs everything in 3D without a window, and hands the picture of it to Slint.

use std::time::{Duration, Instant};

use bevy::app::{Plugins, TaskPoolOptions, TaskPoolPlugin};
use bevy::camera::{ImageRenderTarget, RenderTarget};
use bevy::ecs::schedule::SingleThreadedExecutor;
use bevy::light::cluster::GlobalClusterSettings;
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::error_handler::{RenderErrorHandler, RenderErrorPolicy};
use bevy::render::pipelined_rendering::PipelinedRenderingPlugin;
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::{Extent3d, TextureFormat};
use bevy::render::renderer::{RenderAdapter, RenderDevice, RenderInstance, RenderQueue};
use bevy::render::texture::GpuImage;
use bevy::time::TimeUpdateStrategy;
use bevy::window::{ExitCondition, RequestRedraw};
use slint::wgpu_30::WGPUConfiguration;

use crate::camera;
use crate::playback::Playback;
use crate::status::Status;
use crate::view::View;

/// Is how many threads help the one that draws.
///
/// More of them wait for each other longer than they work, and Bevy can't go on without any.
const HELPERS: usize = 1;

/// Has the 3D world.
pub(crate) struct Stage {
    app: App,
    picture: Handle<Image>,
    /// Is when everything last went on.
    last: Instant,
    /// Is false after a pause, which nothing should catch up on.
    is_awake: bool,
}

/// Tells that the graphics card failed, after which Bevy draws nothing any more.
fn report(world: &mut World) {
    let problem = Status::Problem("The graphics card stopped drawing. Restart the viewer.".into());
    // This runs again with every update after the error.
    if world.resource_mut::<Status>().set_if_neq(problem) {
        world.write_message(RequestRedraw);
    }
}

/// Lets systems run one after the other.
///
/// There are hundreds of tiny ones, and waking other threads for them takes longer than they do.
fn run_on_one_thread(world: &mut World) {
    for (_, schedule) in world.resource_mut::<Schedules>().iter_mut() {
        schedule.set_executor(SingleThreadedExecutor::new());
    }
}

impl Stage {
    /// Prepares the world with these plugins, and the camera that draws it.
    pub(crate) fn new<M>(plugins: impl Plugins<M>) -> Self {
        let mut app = App::new();
        let mut threads = TaskPoolOptions::default();
        threads.compute.max_threads = HELPERS;
        app.add_plugins(
            DefaultPlugins
                .set(TaskPoolPlugin {
                    task_pool_options: threads,
                })
                .set(WindowPlugin {
                    primary_window: None,
                    exit_condition: ExitCondition::DontExit,
                    ..default()
                })
                // The picture has to be finished when Slint draws it.
                .disable::<PipelinedRenderingPlugin>(),
        )
        .add_plugins(plugins)
        .insert_resource(RenderErrorHandler(|_, world, _| {
            report(world);
            RenderErrorPolicy::StopRendering
        }));
        app.finish();
        app.cleanup();
        // The sun is the only light, so there are no lamps to sort in each frame.
        app.world_mut()
            .resource_mut::<GlobalClusterSettings>()
            .gpu_clustering = None;
        let render = app.sub_app_mut(RenderApp).world_mut();
        run_on_one_thread(render);
        run_on_one_thread(app.world_mut());
        // Bevy writes colors as the screen needs them, and Slint reads them without any change.
        let mut picture = Image::new_target_texture(
            1,
            1,
            TextureFormat::Rgba8Unorm,
            Some(TextureFormat::Rgba8UnormSrgb),
        );
        picture.data = None;
        // Bevy would copy the last picture into a new size, which this kind of picture forbids.
        picture.copy_on_resize = false;
        let world = app.world_mut();
        let picture = world.resource_mut::<Assets<Image>>().add(picture);
        camera::create(world, picture.clone());
        Stage {
            app,
            picture,
            last: Instant::now(),
            is_awake: false,
        }
    }

    pub(crate) fn app(&mut self) -> &mut App {
        &mut self.app
    }

    pub(crate) fn world(&mut self) -> &mut World {
        self.app.world_mut()
    }

    /// Returns what Slint needs to use the same graphics card, which spares copying pictures.
    pub(crate) fn graphics(&self) -> WGPUConfiguration {
        let world = self.app.world();
        let render = self.app.sub_app(RenderApp).world();
        WGPUConfiguration::Manual {
            instance: (**render.resource::<RenderInstance>()).clone(),
            adapter: (**world.resource::<RenderAdapter>()).clone(),
            device: world.resource::<RenderDevice>().wgpu_device().clone(),
            queue: (**world.resource::<RenderQueue>()).clone(),
        }
    }

    /// Returns whether something still moves.
    pub(crate) fn is_awake(&self) -> bool {
        self.is_awake
    }

    /// Gives the picture a size in real pixels, of which `scale` are as long as one of Slint's.
    ///
    /// Returns whether that changed anything.
    pub(crate) fn resize(&mut self, size: UVec2, scale: f32) -> bool {
        let world = self.app.world_mut();
        let size = size.max(UVec2::ONE);
        let mut images = world.resource_mut::<Assets<Image>>();
        let mut is_changed = images.get(&self.picture).map(Image::size) != Some(size);
        if is_changed && let Some(mut picture) = images.get_mut(&self.picture) {
            picture.resize(Extent3d {
                width: size.x,
                height: size.y,
                depth_or_array_layers: 1,
            });
        }
        let mut view = world.query_filtered::<&mut RenderTarget, With<View>>();
        for mut target in view.iter_mut(world) {
            if let RenderTarget::Image(old) = &*target
                && old.scale_factor != scale
            {
                *target = RenderTarget::Image(ImageRenderTarget {
                    handle: self.picture.clone(),
                    scale_factor: scale,
                });
                is_changed = true;
            }
        }
        is_changed
    }

    /// Lets everything go on, and returns whether it wants to do so again soon.
    pub(crate) fn update(&mut self) -> bool {
        let passed = std::mem::replace(&mut self.last, Instant::now()).elapsed();
        let is_playing = self.world().resource::<Playback>().is_playing;
        let passed = if self.is_awake || is_playing {
            passed
        } else {
            Duration::ZERO
        };
        self.pass(passed)
    }

    /// Lets this much time pass, and returns whether everything wants to go on again soon.
    pub(crate) fn pass(&mut self, passed: Duration) -> bool {
        self.world()
            .insert_resource(TimeUpdateStrategy::ManualDuration(passed));
        self.app.update();
        let mut wishes = self.world().resource_mut::<Messages<RequestRedraw>>();
        self.is_awake = wishes.drain().count() > 0;
        self.is_awake
    }

    /// Returns whether the last update drew the view.
    pub(crate) fn has_drawn(&mut self) -> bool {
        let world = self.world();
        let mut view = world.query_filtered::<&Camera, With<View>>();
        view.single(world).is_ok_and(|camera| camera.is_active)
    }

    /// Returns the picture of the view.
    pub(crate) fn picture(&self) -> Option<slint::Image> {
        let render = self.app.get_sub_app(RenderApp)?;
        let images = render.world().resource::<RenderAssets<GpuImage>>();
        let texture = &images.get(&self.picture)?.texture;
        slint::Image::try_from((**texture).clone()).ok()
    }
}
