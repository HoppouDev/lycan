//! Has the light of the map, and how far its shadows reach.

use bevy::camera::visibility::RenderLayers;
use bevy::light::cascade::{Cascade, Cascades};
use bevy::light::{
    CascadeShadowConfig, CascadeShadowConfigBuilder, DirectionalLightShadowMap, NotShadowCaster,
    ShadowFilteringMethod,
};
use bevy::prelude::*;
use lycan_recording::METERS;

use super::camera::MapView;
use super::cascades::{EVERYTHING, Shadows};
use super::land::Land;
use super::shadows::Casters;
use super::{CurrentWeather, MAP_LAYER};

/// Points to the sun without a map that has one, high enough to light most ways.
pub const SUN: Vec3 = Vec3::new(-0.5, 0.75, 0.45);
/// Is how far shadows of the whole map reach in meters.
const SHADOWS: f32 = 1200.0;
/// Is how far the sharpest of them reach in meters.
const NEAR_SHADOWS: f32 = 34.0;
/// Is how many times shadows get less sharp on the way.
const CASCADES: usize = 3;
/// Is how many pixels their pictures have on each side.
const SIDE: usize = 2048;

/// Marks a plant that throws a shadow, unless the shadows have the lowest level.
#[derive(Clone, Component, Copy, Debug)]
pub(super) struct Leafy;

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
        whole(),
        Transform::from_translation(SUN).looking_at(Vec3::ZERO, Vec3::Y),
        RenderLayers::layer(MAP_LAYER),
    ));
}

/// Takes over a level of shadows when it changes.
#[expect(
    clippy::too_many_arguments,
    reason = "Bevy gives systems everything they use as a parameter"
)]
pub(super) fn choose(
    mut commands: Commands,
    shadows: Res<Shadows>,
    views: Query<(Entity, &MapView, Option<&ShadowFilteringMethod>)>,
    mut casters: ResMut<Casters>,
    mut size: ResMut<DirectionalLightShadowMap>,
    mut suns: Query<(&mut DirectionalLight, &mut CascadeShadowConfig), With<MapSun>>,
    plants: Query<(Entity, Ref<Leafy>)>,
    mut last: Local<Option<Shadows>>,
) {
    // From above, no distance to the camera could limit anything.
    let is_above = views.iter().any(|(_, view, _)| !view.has_perspective());
    let shadows = if is_above { Shadows::Whole } else { *shadows };
    // Bevy tells shaders which filter a camera has, so this picks the short one for the lowest level.
    let filter = match shadows {
        Shadows::Low => ShadowFilteringMethod::Hardware2x2,
        _ => ShadowFilteringMethod::default(),
    };
    for (view, _, last) in &views {
        if last != Some(&filter) {
            commands.entity(view).insert(filter);
        }
    }
    let is_other = *last != Some(shadows);
    for (plant, leafy) in &plants {
        if leafy.is_added() || is_other {
            let mut plant = commands.entity(plant);
            match shadows {
                Shadows::Low => plant.insert(NotShadowCaster),
                _ => plant.remove::<NotShadowCaster>(),
            };
        }
    }
    if !is_other {
        return;
    }
    *last = Some(shadows);
    casters.looks += 1;
    let level = shadows.level();
    size.size = level.map_or(SIDE, |level| level.side);
    for (mut sun, mut config) in &mut suns {
        *config = match level {
            // Only how many bounds there are counts, because `begin` replaces all parts.
            Some(level) => CascadeShadowConfig {
                bounds: (1..=level.parts).map(|i| i as f32).collect(),
                overlap_proportion: 0.0,
                minimum_distance: 0.1,
            },
            None => whole(),
        };
        // The shader knows the level by these two values, because it gets no others.
        sun.shadow_depth_bias = match level {
            Some(level) => f32::from(level.softness),
            None => DirectionalLight::DEFAULT_SHADOW_DEPTH_BIAS,
        };
    }
}

/// Returns the parts in which everything on the map throws shadows.
fn whole() -> CascadeShadowConfig {
    CascadeShadowConfigBuilder {
        num_cascades: CASCADES,
        first_cascade_far_bound: NEAR_SHADOWS,
        maximum_distance: SHADOWS,
        ..default()
    }
    .build()
}

/// Replaces the parts of Bevy by those of the game, or lets them begin higher for the whole map.
pub(super) fn begin(
    shadows: Res<Shadows>,
    mut suns: Query<(&GlobalTransform, &mut Cascades), With<MapSun>>,
    mut views: Query<(&GlobalTransform, &mut MapView)>,
) {
    let is_above = views.iter().any(|(_, view)| !view.has_perspective());
    let level = shadows.level().filter(|_| !is_above);
    for (sun, mut cascades) in &mut suns {
        for (view, parts) in &mut cascades.cascades {
            let Ok((place, mut view)) = views.get_mut(*view) else {
                continue;
            };
            let to_sun = *sun.back();
            if view.sun != to_sun {
                view.sun = to_sun;
            }
            *parts = match level {
                Some(level) => level.cascades(&view.clip, place, sun.rotation()),
                None => (parts.iter())
                    .map(|part| beginning_higher(part, place.translation()))
                    .collect(),
            };
            mark_sharpest(parts);
        }
    }
}

/// Lets the shader of plants know the sharpest part, in which alone they sway.
///
/// Nothing is drawn with this matrix, because `clip_from_world` already has all of it.
fn mark_sharpest(parts: &mut [Cascade]) {
    if let Some(part) = parts.first_mut() {
        part.clip_from_cascade.x_axis.y = 1.0;
    }
}

/// Returns the same part of the shadows with enough space toward the sun for everything.
fn beginning_higher(part: &Cascade, view: Vec3) -> Cascade {
    let [toward_sun, begin] = [
        part.world_from_cascade.z_axis,
        part.world_from_cascade.w_axis,
    ]
    .map(Vec4::truncate);
    let more = ((view - begin).dot(toward_sun) + EVERYTHING * METERS).max(0.0);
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
    fn shadows_of_the_whole_map_begin_beyond_all_of_it() {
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
        let view = vec3(1.0, 2.0, 3.0);
        let new = beginning_higher(&part, view);

        let limit = view + SUN.normalize() * EVERYTHING * METERS;
        assert!((new.clip_from_world.project_point3(limit).z - 1.0).abs() < 1e-4);
        // Everything else stays where it was.
        let end = sun.transform_point(vec3(10.0, -20.0, -50.0));
        let [old, new] = [part, new].map(|part| part.clip_from_world.project_point3(end));
        assert!(old.distance(new) < 1e-4, "{old} became {new}");
    }
}
