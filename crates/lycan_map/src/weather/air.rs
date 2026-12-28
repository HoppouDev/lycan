//! Describes light, haze, clouds and rain, and blends them from one weather to another.

use glam::{Vec3, Vec4, Vec4Swizzles};
use serde_json::Value;

use crate::error::Error;
use crate::json::numbers;

/// Is what one sees of the weather at a moment. All colors are linear.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Air {
    /// Is how bright the sun is.
    pub sun_color: Vec3,
    /// Is how bright everything is without the sun.
    pub sky_color: Vec3,
    /// Is the haze that fills a part of the map.
    pub mist: Mist,
    /// Is the haze that hides what is far away.
    pub distance: Distance,
    /// Is how many clouds there are.
    pub clouds: f32,
    /// Are two colors, between which each cloud has its own.
    pub cloud_colors: [Vec3; 2],
    /// Is how many drops fall in a second around a player.
    pub rain: f32,
}

/// Is haze in which one sees the rays of the sun.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Mist {
    /// Is how dense it is.
    pub strength: f32,
    /// Is the color in which it shines.
    pub tint: Vec3,
    /// Is how much of the light of the sun it scatters.
    pub sun: f32,
}

/// Is haze that has the color of the sky, and gets denser with the distance.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Distance {
    /// Is from how many inches on it can be seen.
    pub start: f32,
    /// Is from how many inches on it hides everything.
    pub end: f32,
    /// Is the exponent with which it gets denser in between.
    pub falloff: f32,
    /// Is multiplied with the color of the sky.
    pub tint: Vec3,
}

impl Air {
    /// Reads the values of a weather, for a map with this light when nothing dims it.
    pub(super) fn read(values: &Value, sun: Vec3, sky: Vec3) -> Result<Self, Error> {
        let number = |name| number(values, name);
        let color = |name| color(values, name);
        Ok(Air {
            sun_color: sun * color("SunLightColorMultiplier")?,
            sky_color: sky * color("SunAmbientColorMultiplier")?,
            mist: Mist {
                strength: number("VolumeFogStrength")?.max(0.0),
                tint: color("VolumeFogTint")?,
                sun: number("SunFog")?,
            },
            distance: Distance {
                start: number("FogStart")?,
                end: number("FogEnd")?,
                falloff: number("FogFalloff")?,
                tint: color("FogTint")?,
            },
            clouds: number("MaxClouds")?.max(0.0),
            cloud_colors: [color("CloudsColor1")?, color("CloudsColor2")?],
            rain: number("RainRate")?.max(0.0),
        })
    }

    /// Returns the air between this one at 0 and another one at 1.
    pub(super) fn blend(&self, other: &Self, share: f32) -> Self {
        let number = |one: f32, other: f32| one + (other - one) * share;
        let color = |one: Vec3, other: Vec3| one.lerp(other, share);
        Air {
            sun_color: color(self.sun_color, other.sun_color),
            sky_color: color(self.sky_color, other.sky_color),
            mist: Mist {
                strength: number(self.mist.strength, other.mist.strength),
                tint: color(self.mist.tint, other.mist.tint),
                sun: number(self.mist.sun, other.mist.sun),
            },
            distance: Distance {
                start: number(self.distance.start, other.distance.start),
                end: number(self.distance.end, other.distance.end),
                falloff: number(self.distance.falloff, other.distance.falloff),
                tint: color(self.distance.tint, other.distance.tint),
            },
            clouds: number(self.clouds, other.clouds),
            cloud_colors: [0, 1].map(|i| color(self.cloud_colors[i], other.cloud_colors[i])),
            rain: number(self.rain, other.rain),
        }
    }
}

/// Reads a number that has to be there.
pub(super) fn number(values: &Value, name: &'static str) -> Result<f32, Error> {
    let number = values[name].as_f64().map(|number| number as f32);
    number
        .filter(|number| number.is_finite())
        .ok_or(Error::Missing(name))
}

/// Reads a color that has to be there, without its alpha.
pub(super) fn color(values: &Value, name: &'static str) -> Result<Vec3, Error> {
    let color = numbers(&values[name]).map(|color| Vec4::from_array(color).xyz());
    color
        .filter(|color| color.is_finite())
        .ok_or(Error::Missing(name))
}
