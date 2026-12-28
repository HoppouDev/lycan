//! Draws voxels with shaders of our own, in between what Bevy draws.

mod average;
pub(crate) mod colors;
mod layer;
pub(crate) mod map;
mod voxels;

use bevy::camera::MainPassResolutionOverride;
use bevy::core_pipeline::core_3d::{main_opaque_pass_3d, main_transparent_pass_3d};
use bevy::core_pipeline::{Core3d, Core3dSystems};
use bevy::ecs::query::QueryItem;
use bevy::prelude::*;
use bevy::render::extract_component::{
    ExtractComponent, ExtractComponentPlugin, UniformComponentPlugin,
};
use bevy::render::extract_resource::ExtractResourcePlugin;
use bevy::render::sync_component::SyncComponent;
use bevy::render::{Render, RenderApp, RenderStartup, RenderSystems};
use bevy::shader::load_shader_library;

pub(crate) use self::layer::Rest;
pub use self::voxels::Look;
pub(crate) use self::voxels::Rays;
pub(crate) use self::voxels::textures::Textures;
use crate::map::{Backdrop, MapView};

/// Has half of the size of a camera's image while it draws at half of the resolution.
#[derive(Clone, Component, Copy, Debug, Default, PartialEq)]
pub(crate) struct Halved {
    pub(crate) now: Option<UVec2>,
    /// Is for the next frame, because the camera of the map needs another size at the same time.
    pub(crate) next: Option<UVec2>,
}

impl SyncComponent<RenderApp> for Halved {
    type Target = MainPassResolutionOverride;
}

impl ExtractComponent<RenderApp> for Halved {
    type QueryData = &'static Self;
    type QueryFilter = ();
    type Out = MainPassResolutionOverride;

    fn extract_component(halved: QueryItem<'_, '_, Self::QueryData>) -> Option<Self::Out> {
        halved.now.map(MainPassResolutionOverride)
    }
}

/// Adds the passes for voxels to every camera with [`Rays`].
#[derive(Debug)]
pub(crate) struct PassesPlugin;

impl Plugin for PassesPlugin {
    fn build(&self, app: &mut App) {
        bevy::asset::embedded_asset!(app, "voxels/voxels.wesl");
        bevy::asset::embedded_asset!(app, "average.wesl");
        bevy::asset::embedded_asset!(app, "map/materials/ground.wesl");
        bevy::asset::embedded_asset!(app, "map/materials/water.wesl");
        bevy::asset::embedded_asset!(app, "map/materials/surface.wesl");
        load_shader_library!(app, "map/materials/light.wesl");
        load_shader_library!(app, "map/materials/grade.wesl");
        app.add_plugins((
            ExtractComponentPlugin::<Rays>::default(),
            ExtractComponentPlugin::<Look>::default(),
            ExtractComponentPlugin::<Halved>::default(),
            ExtractComponentPlugin::<Rest>::default(),
            ExtractComponentPlugin::<Backdrop>::default(),
            ExtractComponentPlugin::<MapView>::default(),
            ExtractResourcePlugin::<Textures>::default(),
            UniformComponentPlugin::<Rays>::default(),
        ));
        let Some(render) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render
            .init_resource::<map::shadows::Kept>()
            .add_systems(RenderStartup, (voxels::prepare, average::prepare))
            .add_systems(
                Render,
                (
                    // The shader gets the number of the frame together with everything else.
                    layer::prepare.in_set(RenderSystems::PrepareViews),
                    map::shadows::leave_out.in_set(RenderSystems::PrepareViews),
                    map::shadows::check.in_set(RenderSystems::Cleanup),
                    average::create_sums.in_set(RenderSystems::PrepareResources),
                ),
            )
            .add_systems(
                Core3d,
                (
                    // Figures hide voxels by their depth, and voxels hide trails by theirs.
                    voxels::draw
                        .in_set(Core3dSystems::MainPass)
                        .after(main_opaque_pass_3d)
                        .before(main_transparent_pass_3d),
                    average::draw.in_set(Core3dSystems::EarlyPostProcess),
                ),
            );
    }
}
