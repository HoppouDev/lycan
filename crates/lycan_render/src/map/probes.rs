//! Puts the pictures into the world that surfaces of the map reflect.

use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::camera::visibility::RenderLayers;
use bevy::light::ParallaxCorrection;
use bevy::prelude::*;
use bevy::render::render_resource::{
    Extent3d, TextureDimension, TextureFormat, TextureViewDescriptor, TextureViewDimension,
};
use lycan_map::Probe;

use super::MAP_LAYER;

/// Is the picture of those that reflect nothing, by which the shader finds them.
pub(crate) const BLACK: Handle<Image> = uuid_handle!("5f6c1f52-8f7e-4f55-9d0a-6b2f6f0f3a41");

/// Creates the black picture.
pub(super) fn prepare(mut images: ResMut<Assets<Image>>) -> Result {
    let size = Extent3d {
        width: 1,
        height: 1,
        depth_or_array_layers: 6,
    };
    let mut black = Image::new_fill(
        size,
        TextureDimension::D2,
        &[0; 8],
        TextureFormat::Rgba16Float,
        RenderAssetUsages::RENDER_WORLD,
    );
    black.texture_view_descriptor = Some(TextureViewDescriptor {
        dimension: Some(TextureViewDimension::Cube),
        ..default()
    });
    images.insert(&BLACK, black)?;
    Ok(())
}

/// Returns a light with this picture.
pub(super) fn reflection(picture: Handle<Image>, intensity: f32) -> EnvironmentMapLight {
    EnvironmentMapLight {
        diffuse_map: picture.clone(),
        specular_map: picture,
        intensity,
        ..default()
    }
}

/// Returns a probe that is behind those with a lower rank.
///
/// Bevy sorts probes by their distance and has only a few numbers for each, so they mean what `probes.wesl` says.
pub(super) fn reflect(rank: usize, probe: &Probe, images: &[Handle<Image>]) -> impl Bundle {
    let (scale, rotation, translation) = probe.place.to_scale_rotation_translation();
    // Bevy only shows a probe while the camera sees a cube with this size around it.
    let size = 2.0 * (probe.low.abs().max(probe.high.abs()).max_element() + probe.fade);
    let picture = probe.picture.map(|picture| images[picture].clone());
    (
        LightProbe {
            falloff: probe.low / size,
        },
        ParallaxCorrection::Custom(probe.high / size),
        reflection(picture.unwrap_or(BLACK), rank as f32 + probe.fade / size),
        Transform {
            translation,
            rotation,
            scale: scale * size,
        },
        RenderLayers::layer(MAP_LAYER),
    )
}
