//! Creates the camera and its light.

use bevy::anti_alias::smaa::Smaa;
use bevy::camera::visibility::RenderLayers;
use bevy::camera::{CameraOutputMode, ClearColorConfig, Hdr, RenderTarget, SubCameraView};
use bevy::camera_controller::pan_orbit_camera::prelude::*;
use bevy::core_pipeline::prepass::DepthPrepass;
use bevy::core_pipeline::tonemapping::{DebandDither, Tonemapping};
use bevy::light::cluster::ClusterConfig;
use bevy::prelude::*;
use bevy::render::view::NoIndirectDrawing;
use lycan_render::{HIGH, Halved, Look, Rays, Rest, SUN, add_camera};

use crate::settings::Settings;
use crate::view::{VIEW_LAYER, View, deep};

/// Returns everything that a camera for voxels needs.
pub(crate) fn camera(
    image: Handle<Image>,
    order: isize,
    sub_camera_view: Option<SubCameraView>,
) -> impl Bundle {
    (
        Camera3d::default(),
        Camera {
            order,
            sub_camera_view,
            // The passes of the renderer begin and end the picture.
            clear_color: ClearColorConfig::None,
            output_mode: CameraOutputMode::Skip,
            ..default()
        },
        RenderTarget::Image(image.into()),
        Hdr,
        Msaa::Off,
        DepthPrepass,
        // There are no lamps, and too few figures to let the graphics card pick them.
        ClusterConfig::Single,
        NoIndirectDrawing,
        // A curve would change the colors, which the legend explains.
        (Tonemapping::None, DebandDither::Disabled),
        Smaa::default(),
        RenderLayers::layer(VIEW_LAYER),
    )
}

/// Smooths the edges of the view and of pictures, unless the settings say otherwise.
pub(crate) fn smooth(
    mut commands: Commands,
    settings: Res<Settings>,
    cameras: Query<(Entity, Has<Smaa>), With<Rays>>,
) {
    for (camera, is_smooth) in &cameras {
        match settings.has_smooth_edges {
            true if !is_smooth => drop(commands.entity(camera).insert(Smaa::default())),
            false if is_smooth => drop(commands.entity(camera).remove::<Smaa>()),
            _ => {}
        }
    }
}

/// Creates the camera and the light for figures.
pub(crate) fn create(world: &mut World, picture: Handle<Image>) {
    world.spawn((
        DirectionalLight {
            illuminance: 1800.0,
            ..default()
        },
        Transform::from_translation(SUN).looking_at(Vec3::ZERO, Vec3::Y),
        RenderLayers::layer(VIEW_LAYER),
    ));
    let controller = PanOrbitCamera {
        perspective: projections::PerspectiveSettings {
            near_clip_limits: 0.05..1.0,
            ..default()
        },
        orthographic: projections::OrthographicSettings {
            near_clip_limits: HIGH..HIGH,
            ..default()
        },
        zoom_limits: zoom::ZoomLimits {
            min_size_per_pixel: 0.001,
            max_size_per_pixel: 5.0,
            zoom_through_objects: true,
        },
        ..default()
    };
    let view = world.spawn((
        View,
        camera(picture, -1, None),
        deep(),
        Transform::default(),
        controller,
        Rays::default(),
        Look::default(),
        Rest::default(),
        Halved::default(),
    ));
    let view = view.id();
    world.resource_scope(|world, mut images: Mut<Assets<Image>>| {
        add_camera(&mut world.commands(), &mut images, view, -3);
    });
    world.flush();
}

#[cfg(test)]
mod tests {

    use super::*;

    #[test]
    fn the_view_is_90_degrees_wide() {
        let mut projection = deep();
        projection.update(1600.0, 900.0);
        let edge = projection
            .get_clip_from_view()
            .project_point3(vec3(1.0, 0.0, -1.0));
        assert!((edge.x - 1.0).abs() < 1e-5, "{edge}");
    }
}
