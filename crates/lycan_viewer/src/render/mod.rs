//! Draws voxels with shaders of our own, in between what Bevy draws.

mod average;
mod layer;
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

pub(crate) use self::layer::{FRAMES, Rest};
pub use self::voxels::Look;
pub(crate) use self::voxels::Rays;
use crate::volume::Textures;

/// Has the names of all passes, by which their times can be found.
pub(crate) const PASSES: [&str; 4] = ["coarse", "layer", "voxels", "average"];

/// Has half of the size of a camera's image while it draws at half of the resolution.
#[derive(Clone, Component, Copy, Debug, Default, PartialEq)]
pub(crate) struct Halved(pub(crate) Option<UVec2>);

impl SyncComponent<RenderApp> for Halved {
    type Target = MainPassResolutionOverride;
}

impl ExtractComponent<RenderApp> for Halved {
    type QueryData = &'static Self;
    type QueryFilter = ();
    type Out = MainPassResolutionOverride;

    fn extract_component(halved: QueryItem<'_, '_, Self::QueryData>) -> Option<Self::Out> {
        halved.0.map(MainPassResolutionOverride)
    }
}

/// Adds the passes for voxels to every camera with [`Rays`].
#[derive(Debug)]
pub(crate) struct PassesPlugin;

impl Plugin for PassesPlugin {
    fn build(&self, app: &mut App) {
        bevy::asset::embedded_asset!(app, "voxels.wesl");
        bevy::asset::embedded_asset!(app, "average.wesl");
        app.add_plugins((
            ExtractComponentPlugin::<Rays>::default(),
            ExtractComponentPlugin::<Look>::default(),
            ExtractComponentPlugin::<Halved>::default(),
            ExtractComponentPlugin::<Rest>::default(),
            ExtractResourcePlugin::<Textures>::default(),
            UniformComponentPlugin::<Rays>::default(),
        ));
        let Some(render) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render
            .add_systems(RenderStartup, (voxels::prepare, average::prepare))
            .add_systems(
                Render,
                (
                    // The shader gets the number of the frame together with everything else.
                    layer::prepare.in_set(RenderSystems::PrepareViews),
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
