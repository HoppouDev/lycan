//! Describes light, haze, clouds and rain, and blends them from one weather to another.

use glam::{FloatExt, Vec3, Vec4, Vec4Swizzles};
use serde_json::Value;

use crate::error::Error;
use crate::json::{number, numbers};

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

/// Is haze that gets denser with the distance.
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
    /// Is how much of it only has the tint and shines around the sun, instead of the color of the sky.
    pub plain: f32,
    /// Is how much of the sky it covers.
    pub on_sky: f32,
}

impl Air {
    /// Reads the values of a weather, for a map with this light when nothing dims it.
    pub(super) fn read(values: &Value, sun: Vec3, sky: Vec3) -> Result<Self, Error> {
        let number = |name| number(values, name);
        let color = |name| color(values, name);
        // Weathers from before the update of December 2026 do not have these.
        let share = |name| self::number(values, name).unwrap_or(0.0).clamp(0.0, 1.0);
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
                plain: share("FogConstantColor"),
                on_sky: share("SkyAffect"),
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
                end: self.distance.end_until(&other.distance, share),
                falloff: number(self.distance.falloff, other.distance.falloff),
                tint: color(self.distance.tint, other.distance.tint),
                plain: number(self.distance.plain, other.distance.plain),
                on_sky: number(self.distance.on_sky, other.distance.on_sky),
            },
            clouds: number(self.clouds, other.clouds),
            cloud_colors: [0, 1].map(|i| color(self.cloud_colors[i], other.cloud_colors[i])),
            rain: number(self.rain, other.rain),
        }
    }
}

impl Distance {
    /// Returns where the haze hides everything between this one at 0 and another one at 1.
    ///
    /// Its density changes evenly, because otherwise all of the change would be at one end.
    fn end_until(&self, other: &Self, share: f32) -> f32 {
        let (one, other) = (self.end, other.end);
        match one > 0.0 && other > 0.0 {
            true => one.recip().lerp(other.recip(), share).recip(),
            false => one.lerp(other, share),
        }
    }
}

/// Reads a color that has to be there, without its alpha.
pub(super) fn color(values: &Value, name: &'static str) -> Result<Vec3, Error> {
    let color = numbers(&values[name]).map(|color| Vec4::from_array(color).xyz());
    color
        .filter(|color| color.is_finite())
        .ok_or(Error::Missing(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn haze_gets_denser_evenly() {
        let air = |end, plain| Air {
            distance: Distance {
                end,
                plain,
                ..Distance::default()
            },
            ..Air::default()
        };
        let half = air(200_000.0, 0.0).blend(&air(10_000.0, 1.0), 0.5).distance;
        assert!((half.end - 19_047.62).abs() < 0.1, "{}", half.end);
        assert_eq!(half.plain, 0.5);
        // There is no density without any haze.
        assert_eq!(
            air(0.0, 0.0).blend(&air(10_000.0, 0.0), 0.5).distance.end,
            5000.0
        );
    }
}
