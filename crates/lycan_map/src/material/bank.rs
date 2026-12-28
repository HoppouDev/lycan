//! Reads what the shader for the banks of rivers needs.

use glam::Vec3;

use super::settings::Settings;
use crate::folders::Folders;
use crate::texture::Content;

/// Has the textures of the bank of a river.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bank<T = usize> {
    /// Are for red, green, blue and the fourth number of the colors of corners.
    pub layers: [BankLayer<T>; 4],
    /// Is how sharply they meet, as a power.
    pub sharpness: f32,
}

/// Is a texture on the bank of a river.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BankLayer<T = usize> {
    /// Has its colors.
    pub colors: T,
    /// Has its directions, which are not folded.
    pub bumps: T,
    /// Is multiplied with its colors.
    pub color: [f32; 3],
    /// Is how often it repeats.
    pub repeats: f32,
    /// Is its average roughness.
    pub roughness: f32,
}

impl<T> Bank<T> {
    /// Replaces all textures, or returns nothing if one of them has no replacement.
    pub(super) fn with<U>(
        &self,
        find: &mut impl FnMut(&T, Content) -> Option<U>,
    ) -> Option<Bank<U>> {
        let mut layer = |i: usize| self.layers[i].with(find);
        Some(Bank {
            layers: [layer(0)?, layer(1)?, layer(2)?, layer(3)?],
            sharpness: self.sharpness,
        })
    }
}

impl<T> BankLayer<T> {
    fn with<U>(&self, find: &mut impl FnMut(&T, Content) -> Option<U>) -> Option<BankLayer<U>> {
        Some(BankLayer {
            colors: find(&self.colors, Content::Colors)?,
            bumps: find(&self.bumps, Content::Numbers)?,
            color: self.color,
            repeats: self.repeats,
            roughness: self.roughness,
        })
    }
}

impl Bank<String> {
    /// Reads the values of a material, or returns nothing if it lacks a texture.
    pub(super) fn read(settings: &Settings, folders: &Folders) -> Option<Self> {
        let layer = |i| BankLayer::read(settings, folders, i);
        Some(Bank {
            layers: [layer(0)?, layer(1)?, layer(2)?, layer(3)?],
            sharpness: settings.float_or("g_flBlendSharpness", 1.0),
        })
    }
}

impl BankLayer<String> {
    fn read(settings: &Settings, folders: &Folders, number: usize) -> Option<Self> {
        let texture = |what| settings.texture(&format!("g_tLayer{number}{what}"));
        let color = settings.color(&format!("g_vLayer{number}Tint"));
        let roughness = settings.average(folders, &format!("g_tLayer{number}Roughness"));
        Some(BankLayer {
            colors: texture("Albedo")?,
            bumps: texture("Normal")?,
            color: color.unwrap_or(Vec3::ONE).to_array(),
            repeats: settings.float_or(&format!("g_flLayer{number}Tiling"), 1.0),
            // One number is enough while no bank has wet and dry places in a texture.
            roughness: roughness.map_or(1.0, |color| color.x),
        })
    }
}
