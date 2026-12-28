//! Reads what the shader needs that only faces have.

use super::settings::Settings;
use crate::texture::Content;

/// Is a face, which has several pictures above each other.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Face<T = usize> {
    /// Are its pictures.
    pub pictures: Pictures<T>,
    /// Is a linear color that is multiplied with the irises.
    pub iris_color: [f32; 3],
    /// Is a linear color that is multiplied with the eyebrows.
    pub eyebrow_color: [f32; 3],
    /// Is the linear color of the extra picture, which only says what it covers.
    pub extra_color: [f32; 3],
    /// Is how much the extra picture covers where it is seen at all.
    pub extra_weight: f32,
    /// Is how much light makes it half as bright as it can be.
    pub threshold: f32,
    /// Is how much more or less light makes it as bright or as dark as it can be.
    pub smoothness: f32,
}

/// Are the pictures of a face.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pictures<T = usize> {
    /// Has the white of the eyes and the lines around it.
    pub eyes: Tile<T>,
    /// Is black in red where the irises are hidden.
    pub eye_mask: Tile<T>,
    /// Has the irises, which are above the eyes.
    pub irises: Tile<T>,
    /// Has something like red cheeks, which is above both.
    pub extra: Tile<T>,
    /// Has the mouth, which is above all of these.
    pub mouth: Tile<T>,
    /// Has the eyebrows, which are above everything.
    pub eyebrows: Tile<T>,
}

/// Is a picture in a sheet that has several of the same size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tile<T = usize> {
    /// Is the texture with all of them.
    pub sheet: T,
    /// Is where the picture starts, as a share of the sheet.
    pub corner: [f32; 2],
    /// Is how much of the sheet the picture has in both directions.
    pub size: [f32; 2],
}

impl Face<String> {
    /// Reads a face with these pictures, whose colors come from an outfit.
    pub(super) fn read(settings: &Settings, pictures: Pictures<String>) -> Self {
        Face {
            pictures,
            iris_color: [1.0; 3],
            eyebrow_color: [1.0; 3],
            extra_color: [1.0; 3],
            extra_weight: settings.float_or("g_flTest", 0.1),
            threshold: settings.float_or("g_flLitThreshold", 0.5),
            smoothness: settings.float_or("g_flLitSmoothness", 0.1),
        }
    }
}

impl<T> Face<T> {
    /// Replaces all textures, or returns nothing if one has no replacement.
    pub(super) fn with<U>(
        &self,
        find: &mut impl FnMut(&T, Content) -> Option<U>,
    ) -> Option<Face<U>> {
        let Pictures {
            eyes,
            eye_mask,
            irises,
            extra,
            mouth,
            eyebrows,
        } = &self.pictures;
        let mut colors = |tile: &Tile<T>| tile.with(Content::Colors, find);
        let pictures = Pictures {
            eyes: colors(eyes)?,
            irises: colors(irises)?,
            extra: colors(extra)?,
            mouth: colors(mouth)?,
            eyebrows: colors(eyebrows)?,
            eye_mask: eye_mask.with(Content::Numbers, find)?,
        };
        Some(Face {
            pictures,
            iris_color: self.iris_color,
            eyebrow_color: self.eyebrow_color,
            extra_color: self.extra_color,
            extra_weight: self.extra_weight,
            threshold: self.threshold,
            smoothness: self.smoothness,
        })
    }
}

impl<T> Tile<T> {
    /// Replaces the texture.
    pub(crate) fn with<U>(
        &self,
        content: Content,
        find: &mut impl FnMut(&T, Content) -> Option<U>,
    ) -> Option<Tile<U>> {
        Some(Tile {
            sheet: find(&self.sheet, content)?,
            corner: self.corner,
            size: self.size,
        })
    }
}
