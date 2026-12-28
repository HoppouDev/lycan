//! Reads what the shader for plants needs, which move in the wind.

use glam::{Vec3, Vec4, Vec4Swizzles};

use super::settings::Settings;
use super::{CUTOUT, Kind, Material};
use crate::texture::Content;

/// Says how a plant changes from its top to its bottom and in the wind.
#[derive(Clone, Debug, PartialEq)]
pub struct Plant<T = usize> {
    /// Is multiplied with the color at the bottom.
    pub bottom: [f32; 3],
    /// Is how far down that color begins, as a power.
    pub bottom_power: f32,
    /// Is the color in strong wind.
    pub wind_color: [f32; 3],
    /// Is how much of the texture is seen.
    pub texture_weight: f32,
    /// Is the wind, if there is any.
    pub wind: Option<Wind<T>>,
}

/// Is the wind in a plant. All lengths are inches.
#[derive(Clone, Debug, PartialEq)]
pub struct Wind<T = usize> {
    /// Says how strong it is in each place.
    pub noise: T,
    /// Says for a part of the map where it blows to.
    pub mask: T,
    /// Is where it blows to everywhere.
    pub direction: [f32; 2],
    /// Is how far the noise moves in a second.
    pub speed: f32,
    /// Is how large the noise is.
    pub size: f32,
    /// Is how far it pushes the top of a plant.
    pub push: f32,
    /// Is how far the noise of small movements moves in a second.
    pub flutter_speed: f32,
    /// Is how large that noise is.
    pub flutter_size: f32,
    /// Is how strong small movements are.
    pub flutter: f32,
    /// Is the middle of the part of the map with the mask.
    pub mask_middle: [f32; 2],
    /// Is how large that part is.
    pub mask_size: f32,
    /// Is how much the mask changes the direction.
    pub mask_strength: f32,
    /// Is how much the red color of a corner delays the wind.
    pub delay: f32,
}

impl<T> Plant<T> {
    /// Replaces all textures, without which there is no wind.
    pub(super) fn with<U>(&self, find: &mut impl FnMut(&T, Content) -> Option<U>) -> Plant<U> {
        Plant {
            bottom: self.bottom,
            bottom_power: self.bottom_power,
            wind_color: self.wind_color,
            texture_weight: self.texture_weight,
            wind: self.wind.as_ref().and_then(|wind| wind.with(find)),
        }
    }
}

impl<T> Wind<T> {
    fn with<U>(&self, find: &mut impl FnMut(&T, Content) -> Option<U>) -> Option<Wind<U>> {
        Some(Wind {
            noise: find(&self.noise, Content::Numbers)?,
            mask: find(&self.mask, Content::Numbers)?,
            direction: self.direction,
            speed: self.speed,
            size: self.size,
            push: self.push,
            flutter_speed: self.flutter_speed,
            flutter_size: self.flutter_size,
            flutter: self.flutter,
            mask_middle: self.mask_middle,
            mask_size: self.mask_size,
            mask_strength: self.mask_strength,
            delay: self.delay,
        })
    }
}

impl Wind<String> {
    /// Reads the wind, or returns nothing if it lacks a texture.
    fn read(settings: &Settings) -> Option<Self> {
        // The defaults are those of the shader.
        let float = |name, default| settings.float_or(name, default);
        let direction = settings.vector("g_vWindDir").unwrap_or(Vec4::NEG_X);
        let middle = settings.vector("g_flWindMaskCenter").unwrap_or(Vec4::ZERO);
        Some(Wind {
            noise: settings.texture("g_tMainNoiseTex")?,
            mask: settings.texture("g_tWindMask")?,
            direction: direction.xy().to_array(),
            speed: float("g_flWindNoiseSpeed", 2.0),
            size: float("g_flWindNoiseTiling", 0.004_812_657_4),
            push: float("g_flWindPushStrength", 100.0),
            flutter_speed: float("g_flFlutterNoiseSpeed", 2.536_656),
            flutter_size: float("g_flFlutterNoiseTiling", 0.001_770_385_8),
            flutter: float("g_flFlutterPushStrength", 0.1),
            mask_middle: middle.xy().to_array(),
            mask_size: float("g_flWindMaskSize", 1000.0),
            mask_strength: float("g_flWindMaskStrength", 10.0),
            delay: float("g_flPhaseOffsetStrength", 1.0),
        })
    }
}

/// Returns a material with this shader.
pub(super) fn read(settings: &Settings, material: Material<String>) -> Material<String> {
    // The defaults are those of the shader.
    let color = |name, default| settings.color(name).unwrap_or(default);
    let green = |other| Vec3::new(other, 1.0, other);
    let tint = color("Tint", Vec3::ONE);
    Material {
        color: (color("BaseColor", green(0.2)) * tint)
            .extend(1.0)
            .to_array(),
        cutout: Some(settings.float_or("g_flClipThreshold", CUTOUT)),
        kind: Kind::Plant(Plant {
            bottom: color("GradientColor", Vec3::ZERO).to_array(),
            bottom_power: settings.float_or("g_flGradientPower", 1.0),
            wind_color: (color("WindColor", green(0.5)) * tint).to_array(),
            texture_weight: settings.float_or("g_flTexWeight", 1.0),
            wind: Wind::read(settings),
        }),
        ..material
    }
}
