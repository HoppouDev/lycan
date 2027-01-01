//! Draws voxels and the map of the game with shaders of its own, in between what Bevy draws.
//!
//! [`RenderPlugin`] adds all of it.
//! A camera with [`Rays`], [`Look`] and [`Rest`] shows voxels, and [`add_camera`] puts the map behind them.

#![forbid(unsafe_code)]
#![expect(
    clippy::needless_pass_by_value,
    clippy::type_complexity,
    reason = "Bevy gives systems everything they use as a parameter, by value"
)]

pub mod colors;
mod edges;
mod finish;
mod layer;
mod map;
mod rest;
mod stroke;
mod voxels;

use bevy::anti_alias::smaa::smaa;
use bevy::asset::embedded_asset;
use bevy::core_pipeline::core_3d::{main_opaque_pass_3d, main_transparent_pass_3d};
use bevy::core_pipeline::{Core3d, Core3dSystems};
use bevy::pbr::{MeshPipelineSystems, main_transmissive_pass_3d};
use bevy::prelude::*;
use bevy::render::extract_component::{ExtractComponentPlugin, UniformComponentPlugin};
use bevy::render::extract_resource::ExtractResourcePlugin;
use bevy::render::{Render, RenderApp, RenderStartup, RenderSystems};
use bevy::shader::load_shader_library;

use self::map::haze::{self, Haze};
use self::map::{blur, contact};

pub use self::map::camera::{Backdrop, MapView, add_camera};
pub use self::map::cascades::Shadows;
pub use self::map::characters::{Cast, Character, Costumes, Falls, Gaze, Links, Moves, Rig};
pub use self::map::dew::{Touch, Touched};
pub use self::map::land::{Land, Terrain};
pub use self::map::light::SUN;
pub use self::map::line::Line;
pub use self::map::objects::{Object, Objects};
pub use self::map::ready::Ready;
pub use self::map::repaint::Repaint;
pub use self::map::skeleton::Skeleton;
pub use self::map::sprites::effects::{Effect, EffectKind, Effects, Rocket};
pub use self::map::things::{Flops, Thing, Way};
pub use self::map::{CurrentWeather, HasMist, MapSystems, Scenery};
pub use self::rest::{HIGH, Halved, Rest};
pub use self::voxels::textures::Textures;
pub use self::voxels::{Look, Rays};

/// Adds everything that draws voxels and maps.
#[derive(Debug)]
pub struct RenderPlugin;

impl Plugin for RenderPlugin {
    fn build(&self, app: &mut App) {
        embed_shaders(app);
        app.add_plugins((
            map::MapPlugin,
            ExtractComponentPlugin::<Rays>::default(),
            ExtractComponentPlugin::<Look>::default(),
            ExtractComponentPlugin::<Halved>::default(),
            ExtractComponentPlugin::<Rest>::default(),
            ExtractComponentPlugin::<Backdrop>::default(),
            ExtractComponentPlugin::<MapView>::default(),
            ExtractComponentPlugin::<Haze>::default(),
            ExtractResourcePlugin::<Textures>::default(),
            ExtractResourcePlugin::<map::shadows::Casters>::default(),
            UniformComponentPlugin::<Rays>::default(),
            UniformComponentPlugin::<Haze>::default(),
        ));
        let Some(render) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render
            .init_resource::<map::shadows::Kept>()
            .add_systems(
                RenderStartup,
                (
                    voxels::prepare,
                    edges::prepare,
                    blur::prepare,
                    contact::prepare,
                    // Only Bevy's own pipeline tells whether shaders can have several pictures.
                    haze::prepare_passes.after(MeshPipelineSystems),
                ),
            )
            .add_systems(
                Render,
                (
                    // The shader gets the number of the frame together with everything else.
                    layer::prepare.in_set(RenderSystems::PrepareViews),
                    // Until then, nobody knows what Bevy is going to draw.
                    finish::choose.in_set(RenderSystems::PrepareBindGroups),
                    map::shadows::leave_out.in_set(RenderSystems::PrepareViews),
                    map::shadows::check.in_set(RenderSystems::Cleanup),
                    blur::replace
                        .after(RenderSystems::PrepareResourcesFlush)
                        .before(RenderSystems::PrepareBindGroups),
                ),
            )
            .add_systems(
                Core3d,
                (
                    finish::begin
                        .in_set(Core3dSystems::MainPass)
                        .before(main_opaque_pass_3d),
                    // Figures hide voxels by their depth, and voxels hide trails by theirs.
                    voxels::draw
                        .in_set(Core3dSystems::MainPass)
                        .after(main_opaque_pass_3d)
                        .before(main_transparent_pass_3d),
                    contact::shade
                        .after(Core3dSystems::Prepass)
                        .before(Core3dSystems::MainPass),
                    haze::fill
                        .after(Core3dSystems::Prepass)
                        .before(Core3dSystems::MainPass),
                    // Water and glass bend a picture that has the haze already.
                    haze::show
                        .in_set(Core3dSystems::MainPass)
                        .after(main_opaque_pass_3d)
                        .before(main_transmissive_pass_3d),
                    blur::fill
                        .in_set(Core3dSystems::MainPass)
                        .after(haze::show)
                        .before(main_transmissive_pass_3d),
                    edges::enlarge.in_set(Core3dSystems::EarlyPostProcess),
                    edges::bend.in_set(Core3dSystems::PostProcess).before(smaa),
                    edges::finish.in_set(Core3dSystems::PostProcess).after(smaa),
                ),
            );
    }

    fn finish(&self, app: &mut App) {
        // The graphics card is only known once all plugins are there.
        app.init_resource::<Textures>();
    }
}

/// Puts all shaders into the program.
fn embed_shaders(app: &mut App) {
    embedded_asset!(app, "edges.wesl");
    load_shader_library!(app, "finish.wesl");
    embedded_asset!(app, "voxels/surface.wesl");
    embedded_asset!(app, "voxels/fog.wesl");
    embedded_asset!(app, "voxels/flat.wesl");
    embedded_asset!(app, "voxels/map.wesl");
    load_shader_library!(app, "voxels/volume.wesl");
    load_shader_library!(app, "voxels/rays.wesl");
    load_shader_library!(app, "voxels/picture.wesl");
    embedded_asset!(app, "map/haze/fill.wesl");
    embedded_asset!(app, "map/haze/show.wesl");
    load_shader_library!(app, "map/haze/haze.wesl");
    load_shader_library!(app, "map/haze/look.wesl");
    embedded_asset!(app, "map/blur/mask.wesl");
    embedded_asset!(app, "map/blur/shrink.wesl");
    embedded_asset!(app, "map/sprites/clouds.wesl");
    load_shader_library!(app, "map/particles/curve.wesl");
    load_shader_library!(app, "map/particles/flight.wesl");
    load_shader_library!(app, "map/particles/looks.wesl");
    load_shader_library!(app, "map/particles/rain.wesl");
    load_shader_library!(app, "map/sprites/light.wesl");
    embedded_asset!(app, "map/materials/ground.wesl");
    embedded_asset!(app, "map/materials/water.wesl");
    embedded_asset!(app, "map/materials/glass.wesl");
    embedded_asset!(app, "map/materials/face.wesl");
    embedded_asset!(app, "map/materials/wings.wesl");
    embedded_asset!(app, "map/materials/surface.wesl");
    load_shader_library!(app, "map/shadow.wesl");
    load_shader_library!(app, "map/materials/light.wesl");
    load_shader_library!(app, "map/materials/behind.wesl");
    load_shader_library!(app, "map/materials/bumps.wesl");
    load_shader_library!(app, "map/materials/prints.wesl");
    load_shader_library!(app, "map/materials/probes.wesl");
    load_shader_library!(app, "map/materials/grade.wesl");
    embedded_asset!(app, "map/contact/shade.wesl");
    load_shader_library!(app, "map/materials/units.wesl");
}
