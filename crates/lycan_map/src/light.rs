//! Reads the light of a map, and what the game does with its colors before they are on the screen.

use glam::{Affine3A, Vec3, Vec4, Vec4Swizzles};
use serde_json::Value;

use crate::json::numbers;

/// Is the light of a map. All colors are linear.
///
/// The defaults are those of the game for a map that sets nothing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Light {
    /// Points to the sun, if the map has one.
    pub sun: Option<Vec3>,
    /// Is how bright the sun is.
    pub sun_color: [f32; 3],
    /// Is how bright everything is without the sun, which is the same from all sides.
    pub sky_color: [f32; 3],
    /// Is multiplied with all light, like the exposure of a photo.
    pub exposure: f32,
    /// Is multiplied with colors at the very end.
    pub brightness: f32,
    /// Is how colorful everything is in the end, where 1 changes nothing.
    pub saturation: f32,
    /// Is how much exempt materials keep their own colors in the end, from 0 to 1.
    pub exemption: f32,
    /// Is how much the exposure leaves out these colors, from 0 to 1.
    pub exposure_exemption: f32,
}

impl Default for Light {
    fn default() -> Self {
        Light {
            sun: None,
            sun_color: [0.913_73, 0.980_39, 1.0],
            sky_color: [1.0; 3],
            exposure: 1.0,
            brightness: 1.0,
            saturation: 1.0,
            exemption: 0.0,
            exposure_exemption: 0.0,
        }
    }
}

impl Light {
    /// Takes over what a component of the scene says about light, if it says anything.
    pub(crate) fn read(&mut self, component: &Value, place: Affine3A) {
        let number = |name: &str, default: f32| {
            component[name]
                .as_f64()
                .map_or(default, |number| number as f32)
        };
        let color = |name: &str| numbers(&component[name]).map(Vec4::from_array);
        match component["__type"].as_str().unwrap_or_default() {
            "Sandbox.DirectionalLight" => {
                // Its light goes forward, which is x in the game.
                self.sun = (-place.transform_vector3(Vec3::X)).try_normalize();
                // Its temperature is left out, because every map so far has a neutral sun.
                if let Some(color) = color("LightColor") {
                    self.sun_color = (color.xyz() * number("Intensity", 1.0)).to_array();
                }
                if let Some(color) = color("SkyColor") {
                    self.sky_color = Vec3::ONE.lerp(color.xyz(), color.w).to_array();
                }
            }
            "Sandbox.Tonemapping" => {
                let least = number("MinimumExposure", 1.0);
                // The game measures how bright the picture is, which only matters between the two.
                let measured = 1.0_f32
                    .max(least)
                    .min(number("MaximumExposure", 3.0).max(least));
                self.exposure = measured * number("ExposureCompensation", 0.0).exp2();
            }
            "Sandbox.ColorAdjustments" => {
                self.brightness = number("Brightness", 1.0);
                self.saturation = number("Saturation", 1.0);
            }
            "Sandbox.ToonExemptTonemapping" => {
                self.exemption = number("Strength", 1.0);
                self.exposure_exemption = number("ExposureExemption", 0.0);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn components_change_only_what_they_name() {
        let mut light = Light::default();
        for component in [
            json!({
                "__type": "Sandbox.DirectionalLight",
                "LightColor": "1,2,3,1", "Intensity": 2.0, "SkyColor": "0,0.5,1,0.5",
            }),
            json!({
                "__type": "Sandbox.Tonemapping",
                "MinimumExposure": 1.0, "MaximumExposure": 1.0, "ExposureCompensation": 1.0,
            }),
            json!({ "__type": "Sandbox.ColorAdjustments", "Saturation": 1.5 }),
            json!({ "__type": "Sandbox.ToonExemptTonemapping", "ExposureExemption": 0.75 }),
            json!({ "__type": "Sandbox.Bloom", "Brightness": 9.0 }),
        ] {
            light.read(&component, Affine3A::IDENTITY);
        }
        let expected = Light {
            sun: Some(Vec3::NEG_X),
            sun_color: [2.0, 4.0, 6.0],
            sky_color: [0.5, 0.75, 1.0],
            exposure: 2.0,
            brightness: 1.0,
            saturation: 1.5,
            exemption: 1.0,
            exposure_exemption: 0.75,
        };
        assert_eq!(light, expected);
    }

    #[test]
    fn broken_numbers_keep_the_defaults() {
        let mut light = Light::default();
        let component = json!({
            "__type": "Sandbox.DirectionalLight", "LightColor": "red", "SkyColor": [1, 2],
        });
        light.read(&component, Affine3A::IDENTITY);
        let sun = Some(Vec3::NEG_X);
        assert_eq!(
            light,
            Light {
                sun,
                ..Light::default()
            }
        );
    }
}
