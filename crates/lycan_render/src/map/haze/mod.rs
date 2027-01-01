//! Fills the air of the map with haze, and puts the sky behind it.

mod passes;

use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::extract_component::ExtractComponent;
use bevy::render::render_resource::{
    Extent3d, ShaderType, TextureDimension, TextureFormat, TextureUsages,
};

use super::camera::{Backdrop, MapView};
use super::land::Land;
use super::{CurrentWeather, HasMist, Scenery};

pub(crate) use self::passes::{fill, prepare as prepare_passes, show};

/// Is the picture of the haze, which all shaders read that draw something after it.
pub(super) const HAZE: Handle<Image> = uuid_handle!("0f0c2f0e-3f0b-4a55-8c4e-6a1d6f0f3b52");
/// Is its size as in the game with high quality, with 16 more layers for what is farther away.
const SIZE: Extent3d = Extent3d {
    width: 192,
    height: 128,
    depth_or_array_layers: 80,
};

/// Is the haze that a camera sees, with the same fields as in the shader and all lengths in inches.
#[derive(Clone, Component, Copy, Debug, Default, ExtractComponent, PartialEq, ShaderType)]
#[extract_app(RenderApp)]
pub(crate) struct Haze {
    /// Is the light of the sun in the color of the mist.
    sun: Vec3,
    /// Is how dense mist is in the middle.
    strength: f32,
    /// Are the corners of the box that has mist, with z up.
    low: Vec3,
    /// Is where the haze begins that hides what is far away.
    start: f32,
    high: Vec3,
    /// Is where it hides everything, or 0 without any.
    end: f32,
    /// Is the color by which it changes the sky.
    tint: Vec3,
    falloff: f32,
    /// Is 1 where the sky is shown, and else 0.
    has_sky: u32,
    /// Is how blurred the sky is in this haze where it begins and ends.
    blur: Vec2,
    /// Is the color of the mist.
    mist: Vec3,
    /// Is how much of the haze for far away has only its tint, and shines around the sun.
    plain: f32,
    /// Is the light of the sun.
    glow: Vec3,
    /// Is how much of the sky that haze covers.
    on_sky: f32,
}

/// Creates the picture for the haze.
pub(super) fn prepare(mut images: ResMut<Assets<Image>>) -> Result {
    let mut picture = Image::new_uninit(
        SIZE,
        TextureDimension::D3,
        TextureFormat::Rgba16Float,
        RenderAssetUsages::RENDER_WORLD,
    );
    picture.texture_descriptor.usage =
        TextureUsages::TEXTURE_BINDING | TextureUsages::STORAGE_BINDING;
    picture.sampler = ImageSampler::linear();
    images.insert(&HAZE, picture)?;
    Ok(())
}

/// Gives each camera for the map the haze of the weather.
pub(super) fn follow(
    land: Res<Land>,
    weather: Res<CurrentWeather>,
    has_mist: Res<HasMist>,
    scenery: Res<Scenery>,
    backdrops: Query<&Backdrop>,
    mut cameras: Query<(&ChildOf, &MapView, &mut Haze)>,
) {
    for (ChildOf(view), map, mut haze) in &mut cameras {
        // From above, nothing is farther away than anything else.
        let mut new = match map.has_perspective() && *scenery != Scenery::Hidden {
            true => Haze::of(&land, &weather),
            false => Haze::default(),
        };
        if !has_mist.0 {
            new.strength = 0.0;
        }
        let has_sky = backdrops.get(*view).is_ok_and(|view| view.sky.is_some());
        new.has_sky = u32::from(has_sky);
        haze.set_if_neq(new);
    }
}

impl Haze {
    /// Returns the haze that a map has in this weather.
    fn of(land: &Land, weather: &CurrentWeather) -> Self {
        let Some(known) = &land.weather else {
            return Haze::default();
        };
        let air = known.air(&weather.0);
        let (mist, distance) = (air.mist, air.distance);
        let [low, high] = known.mist.unwrap_or_default();
        let blur = known.blur;
        Haze {
            sun: air.sun_color * mist.sun * mist.tint,
            strength: known.mist.map_or(0.0, |_| mist.strength),
            low,
            high,
            start: distance.start,
            end: blur.map_or(0.0, |_| distance.end),
            tint: distance.tint,
            falloff: distance.falloff,
            blur: blur.unwrap_or_default().into(),
            mist: mist.tint,
            plain: distance.plain,
            glow: air.sun_color,
            on_sky: distance.on_sky,
            ..default()
        }
    }

    /// Returns whether there is no mist.
    fn is_clear(&self) -> bool {
        self.strength <= 0.0
    }

    /// Returns where the haze for far away starts and ends, and its falloff.
    pub(crate) fn range(&self) -> Vec3 {
        vec3(self.start, self.end, self.falloff)
    }
}
