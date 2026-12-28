//! Has the light of the map, and how far its shadows reach.

use bevy::camera::visibility::RenderLayers;
use bevy::light::CascadeShadowConfigBuilder;
use bevy::prelude::*;

use super::camera::MapView;
use super::land::Land;
use super::{CurrentWeather, MAP_LAYER};

/// Points to the sun without a map that has one, high enough to light most ways.
pub const SUN: Vec3 = Vec3::new(-0.5, 0.75, 0.45);
/// Is how far shadows reach in meters.
const SHADOWS: f32 = 1200.0;
/// Is how far the sharpest shadows reach in meters, which is about as in the game.
const NEAR_SHADOWS: f32 = 30.0;
/// Is how many times shadows get less sharp on the way.
const CASCADES: usize = 3;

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
    weather: Res<CurrentWeather>,
    mut lights: Query<&mut Transform, With<DirectionalLight>>,
    mut suns: Query<&mut DirectionalLight, With<MapSun>>,
    mut skies: Query<&mut AmbientLight, With<MapView>>,
) {
    let place = Transform::from_translation(land.sun()).looking_at(Vec3::ZERO, Vec3::Y);
    for mut light in &mut lights {
        light.set_if_neq(place);
    }
    // The shaders of the map take these colors as they are, and not as an amount of light.
    let air = land.weather().map(|known| known.air(&weather.0));
    let colors = match air {
        Some(air) => [air.sun_color, air.sky_color],
        None => [land.light.sun_color, land.light.sky_color].map(Vec3::from),
    };
    let [sun, sky] = colors.map(|color| Color::LinearRgba(LinearRgba::from_vec3(color)));
    for mut light in &mut suns {
        if (light.color, light.illuminance) != (sun, 1.0) {
            (light.color, light.illuminance) = (sun, 1.0);
        }
    }
    for mut light in &mut skies {
        if (light.color, light.brightness) != (sky, 1.0) {
            (light.color, light.brightness) = (sky, 1.0);
        }
    }
}
