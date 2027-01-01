//! Reads what the shader for fur needs.

use glam::Vec3;

use super::settings::Settings;
use super::{Kind, Material};
use crate::folders::Folders;
use crate::texture::Content;

/// Is the picture with noise that the engine gives to all shaders.
const NOISE: &str = "textures/dev/blue_noise_256.vtex";

/// Says how fur looks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fur<T = usize> {
    /// Says how long the hair is.
    pub noise: T,
    /// Is how often the noise repeats.
    pub repeats: f32,
    /// Is how much the noise darkens the color.
    pub darkness: f32,
    /// Is added to the color at the edge.
    pub rim: [f32; 3],
    /// Is how thin the edge is, as a power.
    pub rim_power: f32,
    /// Is how much of the edge has all of its color.
    pub rim_width: f32,
    /// Is the shortest hair.
    pub shortest: f32,
    /// Says whether the colors of corners are not linear.
    pub is_curved: bool,
    /// Has directions as colors, which the game does not take for plain numbers.
    pub bumps: Option<T>,
    /// Moves its hair, if there is any wind.
    pub breeze: Option<Breeze<T>>,
}

/// Says how the wind moves fur, which goes further the longer its hair is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Breeze<T = usize> {
    /// Says how strong the wind is.
    pub noise: T,
    /// Is how far it moves the longest hair in inches, along x, y and z alike.
    pub push: f32,
    /// Is how often the noise repeats.
    pub repeats: f32,
    /// Is how fast the noise moves.
    pub pace: f32,
}

impl<T> Fur<T> {
    /// Replaces all textures, or returns nothing if one of them has no replacement.
    pub(super) fn with<U>(
        &self,
        find: &mut impl FnMut(&T, Content) -> Option<U>,
    ) -> Option<Fur<U>> {
        Some(Fur {
            noise: find(&self.noise, Content::Numbers)?,
            repeats: self.repeats,
            darkness: self.darkness,
            rim: self.rim,
            rim_power: self.rim_power,
            rim_width: self.rim_width,
            shortest: self.shortest,
            is_curved: self.is_curved,
            bumps: (self.bumps.as_ref()).and_then(|name| find(name, Content::Colors)),
            breeze: self.breeze.as_ref().and_then(|breeze| {
                Some(Breeze {
                    noise: find(&breeze.noise, Content::Numbers)?,
                    push: breeze.push,
                    repeats: breeze.repeats,
                    pace: breeze.pace,
                })
            }),
        })
    }
}

impl Fur<String> {
    /// Reads the values of a material, or returns nothing if it lacks a texture.
    fn read(settings: &Settings) -> Option<Self> {
        let rim = settings.color("g_vRimColour").unwrap_or(Vec3::ZERO);
        let breeze = Breeze {
            noise: NOISE.to_owned(),
            push: settings.float_or("g_flWind", 0.36),
            repeats: settings.float_or("g_flWindFreq", 0.36),
            pace: settings.float_or("g_flWindNoise", 0.36),
        };
        Some(Fur {
            noise: settings.texture("g_tFurNoise")?,
            repeats: settings.float_or("g_flNoiseTiling", 1.0),
            darkness: settings.float_or("g_flNoiseAlbedoMultiply", 0.0),
            rim: rim.to_array(),
            rim_power: settings.float_or("g_flRimPower", 1.0),
            rim_width: settings.float_or("g_flRimFudge", 0.01),
            shortest: settings.float_or("g_flMinClipFudge", 0.0),
            is_curved: settings.is_on("g_bSrgbToLinearColorSpace"),
            bumps: settings.texture("g_tNormal"),
            breeze: (breeze.push != 0.0).then_some(breeze),
        })
    }
}

/// Returns a material with this shader.
pub(super) fn read(
    settings: &Settings,
    folders: &Folders,
    material: Material<String>,
) -> Material<String> {
    let average = |name, default| {
        let color = settings.average(folders, name);
        color.map_or(default, |color| color.x)
    };
    Material {
        // The texture already has the color of the material.
        color: [1.0; 4],
        texture: settings.texture("g_tBaseColor"),
        roughness: average("g_tRoughness", 1.0),
        metalness: average("g_tMetalness", 0.0),
        kind: Fur::read(settings).map_or(Kind::Plain, Kind::Fur),
        ..material
    }
}
