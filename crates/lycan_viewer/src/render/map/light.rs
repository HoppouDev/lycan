//! Has the light of the map, and how far its shadows reach.

use bevy::camera::visibility::RenderLayers;
use bevy::light::cascade::Cascade;
use bevy::light::{CascadeShadowConfigBuilder, Cascades};
use bevy::prelude::*;
use lycan_recording::METERS;

use super::MAP_LAYER;
use super::camera::MapView;
use super::land::Land;

/// Points to the sun without a map that has one, high enough to light most ways.
pub(crate) const SUN: Vec3 = Vec3::new(-0.5, 0.75, 0.45);
/// Is how far shadows reach in meters.
const SHADOWS: f32 = 1200.0;
/// Is how far the sharpest shadows reach in meters, which is about as in the game.
const NEAR_SHADOWS: f32 = 30.0;
/// Is how many times shadows get less sharp on the way.
const CASCADES: usize = 3;
/// Is how much nearer to the sun something can be and still throw a shadow, in meters.
///
/// The game has the same limit near the camera, where trees far away would shade the ground otherwise.
const NEAR_CASTERS: f32 = 4096.0 * METERS;
/// Is the same for the least sharp shadows.
const FAR_CASTERS: f32 = 131_072.0 * METERS;

/// Marks the sun that only lights the map.
#[derive(Clone, Component, Copy, Debug)]
pub(super) struct MapSun;

/// Creates the light for the map, which no figure gets.
pub(super) fn create(mut commands: Commands) {
    commands.spawn((
        MapSun,
        DirectionalLight {
            shadow_maps_enabled: true,
            ..default()
        },
        CascadeShadowConfigBuilder {
            num_cascades: CASCADES,
            first_cascade_far_bound: NEAR_SHADOWS,
            maximum_distance: SHADOWS,
            ..default()
        }
        .build(),
        Transform::from_translation(SUN).looking_at(Vec3::ZERO, Vec3::Y),
        RenderLayers::layer(MAP_LAYER),
    ));
}

/// Turns all lights to where the sun of the map is, and gives the map the colors of its light.
pub(super) fn shine(
    land: Res<Land>,
    mut lights: Query<&mut Transform, With<DirectionalLight>>,
    mut suns: Query<&mut DirectionalLight, With<MapSun>>,
    mut skies: Query<&mut AmbientLight, With<MapView>>,
) {
    let place = Transform::from_translation(land.sun()).looking_at(Vec3::ZERO, Vec3::Y);
    for mut light in &mut lights {
        light.set_if_neq(place);
    }
    // The shaders of the map take these colors as they are, and not as an amount of light.
    let [sun, sky] = [land.light.sun_color, land.light.sky_color]
        .map(|color| Color::LinearRgba(LinearRgba::from_f32_array_no_alpha(color)));
    for mut light in &mut suns {
        if light.color != sun {
            (light.color, light.illuminance) = (sun, 1.0);
        }
    }
    for mut light in &mut skies {
        if light.color != sky {
            (light.color, light.brightness) = (sky, 1.0);
        }
    }
}

/// Sets how near to the sun something can throw shadows, which Bevy does not limit.
pub(super) fn reach(mut suns: Query<&mut Cascades, With<MapSun>>) {
    for mut cascades in &mut suns {
        for cascades in cascades.cascades.values_mut() {
            for (i, cascade) in cascades.iter_mut().enumerate() {
                let more = match i + 1 < CASCADES {
                    true => NEAR_CASTERS,
                    false => FAR_CASTERS,
                };
                *cascade = deeper(cascade, more);
            }
        }
    }
}

/// Returns a part of the shadows that begins this much nearer to the sun, and ends at the same place.
fn deeper(cascade: &Cascade, more: f32) -> Cascade {
    let mut clip_from_cascade = cascade.clip_from_cascade;
    // The depth is 0 at the far end and 1 at the near one, which was at a height of 0.
    let depth = 1.0 / clip_from_cascade.z_axis.z;
    clip_from_cascade.z_axis.z = 1.0 / (depth + more);
    clip_from_cascade.w_axis.z = depth / (depth + more);
    Cascade {
        clip_from_cascade,
        clip_from_world: clip_from_cascade * cascade.world_from_cascade.inverse(),
        ..cascade.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shadows_begin_nearer_to_the_sun_and_end_at_the_same_place() {
        let clip_from_cascade = Mat4::from_cols(
            Vec4::X,
            Vec4::Y,
            vec4(0.0, 0.0, 0.1, 0.0),
            vec4(0.0, 0.0, 1.0, 1.0),
        );
        let cascade = Cascade {
            world_from_cascade: Mat4::from_translation(vec3(0.0, 0.0, 5.0)),
            clip_from_cascade,
            clip_from_world: Mat4::IDENTITY,
            texel_size: 1.0,
        };
        let deeper = deeper(&cascade, 100.0);
        let depth = |z: f32| deeper.clip_from_world.project_point3(Vec3::Z * z).z;
        assert!((depth(105.0) - 1.0).abs() < 1e-5);
        assert!(depth(-5.0).abs() < 1e-5);
    }
}
