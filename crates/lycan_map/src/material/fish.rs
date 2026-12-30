//! Reads what the shader for fish needs.

use super::settings::Settings;
use crate::texture::Content;

/// Is the skin of a fish, which flops while somebody holds it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fish<T = usize> {
    /// Is how much light from all sides colors the shade, from 0 to 1.
    pub ambience: f32,
    /// Has in red how much each place shines on its own, if any does.
    pub glow: Option<T>,
    /// Is how bright that is.
    pub glow_strength: f32,
    /// Says how it shines if it is a shiny one, unless it can't.
    pub shimmer: Option<Shimmer<T>>,
    /// Says how it bends, which belongs to the fish and not to its material.
    pub bend: Bend,
}

/// Says how a shiny fish shines, whose edges have the colors of the rainbow.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shimmer<T = usize> {
    /// Has these colors from left to right.
    pub colors: T,
    /// Moves them around.
    pub noise: T,
    /// Are how often the noise repeats, how strong it is, and how far it moves in a second.
    pub waves: [f32; 4],
    /// Are the power of the edge and what is added to it, first for the color and then for its strength.
    pub edges: [f32; 4],
    /// Are how much the skin gets this color, and how bright it shines on its own.
    pub strength: [f32; 2],
    /// Is the color at the very edge.
    pub rim: [f32; 3],
    /// Are how narrow this edge is, and how bright.
    pub rim_shape: [f32; 2],
}

/// Says how a fish bends, whose tail is in the direction of +y.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bend {
    /// Is the middle from side to side and from the belly to the back, in inches.
    pub middle: [f32; 2],
    /// Is how long the fish is.
    pub length: f32,
    /// Is the direction to which it bends.
    pub toward: [f32; 3],
    /// Is by how many radians it turns for each inch from its middle.
    pub strength: f32,
}

impl Fish<String> {
    pub(super) fn read(settings: &Settings) -> Self {
        let glow_strength = settings.float_or("g_flEmissionStrength", 0.0);
        let glow = settings.texture("g_tEmissionMask");
        Fish {
            ambience: settings.float_or("g_flAmbientWeight", 0.3),
            glow: glow.filter(|_| glow_strength > 0.0),
            glow_strength,
            shimmer: Shimmer::read(settings),
            bend: Bend::default(),
        }
    }
}

impl Shimmer<String> {
    fn read(settings: &Settings) -> Option<Self> {
        let number = |name, default| settings.float_or(name, default);
        let scroll = settings.vector("g_vNoiseScrollSpeed").unwrap_or_default();
        let rim = settings.color("g_vFresnelColor");
        Some(Shimmer {
            colors: settings.texture("g_tIridescentColor")?,
            noise: settings.texture("g_tIridescenceNoise")?,
            waves: [
                number("g_flNoiseTiling", 1.0),
                number("g_flNoiseStrength", 0.0),
                scroll.x,
                scroll.y,
            ],
            edges: [
                number("g_flIridescenceFresnelPower", 1.0),
                number("g_flIridescenceFresnelBias", 0.0),
                number("g_flWeightFresnelPower", 1.0),
                number("g_flWeightFresnelPowerBias", 0.0),
            ],
            strength: [
                number("g_flIridescenceStrength", 1.0),
                number("g_flIridescenceEmission", 0.0),
            ],
            rim: rim.map_or([0.4, 0.8, 1.0], |rim| rim.to_array()),
            rim_shape: [
                number("g_flFresnelPower", 5.0),
                number("g_flFresnelStrength", 0.0),
            ],
        })
    }
}

impl<T> Fish<T> {
    /// Replaces all textures, and shines nowhere without its mask.
    pub(super) fn with<U>(&self, find: &mut impl FnMut(&T, Content) -> Option<U>) -> Fish<U> {
        Fish {
            ambience: self.ambience,
            glow: self
                .glow
                .as_ref()
                .and_then(|glow| find(glow, Content::Numbers)),
            glow_strength: self.glow_strength,
            shimmer: self.shimmer.as_ref().and_then(|shimmer| {
                Some(Shimmer {
                    colors: find(&shimmer.colors, Content::Colors)?,
                    noise: find(&shimmer.noise, Content::Numbers)?,
                    waves: shimmer.waves,
                    edges: shimmer.edges,
                    strength: shimmer.strength,
                    rim: shimmer.rim,
                    rim_shape: shimmer.rim_shape,
                })
            }),
            bend: self.bend,
        }
    }
}
