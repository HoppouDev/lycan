//! Has the light of the map, and how far its shadows reach.

use bevy::camera::visibility::RenderLayers;
use bevy::light::CascadeShadowConfigBuilder;
use bevy::light::cascade::{Cascade, Cascades};
use bevy::prelude::*;
use lycan_recording::METERS;

use super::camera::MapView;
use super::land::Land;
use super::{CAST_LAYER, CurrentWeather, MAP_LAYER};

/// Points to the sun without a map that has one, high enough to light most ways.
pub const SUN: Vec3 = Vec3::new(-0.5, 0.75, 0.45);
/// Is how far shadows reach in meters.
const SHADOWS: f32 = 1200.0;
/// Is how far the sharpest shadows reach in meters, so that the whole ball below has them.
const NEAR_SHADOWS: f32 = 34.0;
/// Are how far ahead the ball is in which the game has its sharpest shadows, and its radius.
const BALL_AHEAD: f32 = 258.0 * METERS;
const BALL_RADIUS: f32 = 1054.0 * METERS;
/// Is how far from that ball toward the sun the game looks for what throws them.
const BEHIND: f32 = 4096.0 * METERS;
/// Is how many times shadows get less sharp on the way.
const CASCADES: usize = 3;

/// Marks the sun that only lights the map and the characters.
#[derive(Clone, Component, Copy, Debug)]
pub(super) struct MapSun;

/// Creates the light for the map and the characters, which no other figure gets.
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
        RenderLayers::from_layers(&[MAP_LAYER, CAST_LAYER]),
    ));
}

/// Lets the depth of the sharpest shadows begin where the game has nothing that throws them.
///
/// What is even closer to the sun still throws them, but always has a depth of 1.
pub(super) fn begin(
    mut suns: Query<&mut Cascades, With<MapSun>>,
    views: Query<&GlobalTransform, With<MapView>>,
) {
    for mut cascades in &mut suns {
        for (view, parts) in &mut cascades.cascades {
            if let (Ok(view), Some(part)) = (views.get(*view), parts.first_mut()) {
                *part = beginning_higher(part, view);
            }
        }
    }
}

/// Returns the same part of the shadows with more space toward the sun.
fn beginning_higher(part: &Cascade, view: &GlobalTransform) -> Cascade {
    let ball = view.translation() + view.forward() * BALL_AHEAD;
    let [toward_sun, begin] = [
        part.world_from_cascade.z_axis,
        part.world_from_cascade.w_axis,
    ]
    .map(Vec4::truncate);
    let more = ((ball - begin).dot(toward_sun) + BALL_RADIUS + BEHIND).max(0.0);
    let depth = part.clip_from_cascade.z_axis.z.recip();
    let flatter = Mat4::from_scale(vec3(1.0, 1.0, depth / (depth + more)));
    Cascade {
        clip_from_cascade: flatter * part.clip_from_cascade,
        clip_from_world: flatter * part.clip_from_world,
        ..part.clone()
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn depth_begins_as_far_toward_the_sun_as_in_the_game() {
        let sun = Transform::from_xyz(5.0, 40.0, -3.0).looking_to(-SUN, Vec3::Y);
        let world_from_cascade = sun.to_matrix();
        // This is how Bevy makes them, here 60 m wide and 50 m deep.
        let clip_from_cascade = Mat4::from_cols(
            Vec4::X / 30.0,
            Vec4::Y / 30.0,
            Vec4::Z / 50.0,
            vec4(0.0, 0.0, 1.0, 1.0),
        );
        let part = Cascade {
            world_from_cascade,
            clip_from_cascade,
            clip_from_world: clip_from_cascade * world_from_cascade.inverse(),
            texel_size: 0.03,
        };
        let view = Transform::from_xyz(1.0, 2.0, 3.0).looking_to(Vec3::X, Vec3::Y);
        let new = beginning_higher(&part, &view.into());

        let limit = vec3(1.0 + BALL_AHEAD, 2.0, 3.0) + SUN.normalize() * (BALL_RADIUS + BEHIND);
        assert!((new.clip_from_world.project_point3(limit).z - 1.0).abs() < 1e-4);
        // Everything else stays where it was.
        let end = sun.transform_point(vec3(10.0, -20.0, -50.0));
        let [old, new] = [part, new].map(|part| part.clip_from_world.project_point3(end));
        assert!(old.distance(new) < 1e-4, "{old} became {new}");
    }
}
