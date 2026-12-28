//! Collects what the scene says about weather, and reads the files that it names.

use glam::{Affine3A, Vec3};
use serde_json::Value;

use super::air::{Air, color, number};
use super::clock::Clock;
use super::{Clouds, Preset, Rain, Weather};
use crate::error::Error;
use crate::folders::Folders;
use crate::json::{list, numbers, path};
use crate::resource::Resource;

/// Has the components of a scene that belong to its weather.
#[derive(Debug, Default)]
pub(crate) struct Found {
    /// Picks the weather, and names the parts that show it.
    manager: Option<Value>,
    /// Names the parts of the rain.
    rain: Option<Value>,
    mist: Option<[Vec3; 2]>,
    blur: Option<[f32; 2]>,
    sprites: Vec<Sprite>,
}

/// Is an object that shows a picture on many small quads.
#[derive(Debug)]
struct Sprite {
    id: String,
    /// Is the id of the object that it is in.
    parent: String,
    picture: String,
    place: Vec3,
}

impl Found {
    /// Takes a component of an object with this id, if it has to do with weather.
    pub(crate) fn add(&mut self, component: &Value, place: Affine3A, id: &str, parent: &str) {
        match component["__type"].as_str().unwrap_or_default() {
            "Sandbox.EnvironmentSystems.Weather.WeatherManager" => {
                self.manager = Some(component.clone());
            }
            "Sandbox.EnvironmentSystems.Weather.FX.RainParticleController" => {
                self.rain = Some(component.clone());
            }
            "Sandbox.VolumetricFogVolume" => self.mist = mist(&component["Bounds"], place),
            "Sandbox.Fog" => {
                let blur = |name| number(component, name).ok();
                self.blur = blur("SkyBlur")
                    .zip(blur("SkyBlurFar"))
                    .map(<[f32; 2]>::from);
            }
            "Sandbox.ParticleSpriteRenderer" => {
                self.sprites
                    .extend(picture(component).map(|picture| Sprite {
                        id: id.to_owned(),
                        parent: parent.to_owned(),
                        picture: picture.to_owned(),
                        place: place.translation.into(),
                    }));
            }
            _ => {}
        }
    }

    /// Reads all weathers, or returns nothing for a map without any.
    ///
    /// # Errors
    ///
    /// Fails when one of them is broken, because the game then picks others than this would.
    pub(crate) fn read(self, folders: &Folders) -> Result<Option<Weather<String>>, Error> {
        let Some(manager) = &self.manager else {
            return Ok(None);
        };
        let sun = color(manager, "BaseSunLightColor")?;
        let sky = color(manager, "BaseSunAmbientColor")?;
        let mut kinds = Vec::new();
        let mut chances = Vec::new();
        for weather in list(&manager["Weather"]) {
            let name = path(weather).ok_or(Error::Missing("weather"))?;
            let file = folders.path(name).ok_or(Error::Missing("weather"))?;
            let json = Resource::open(&file)?.json()?;
            kinds.push(Preset {
                name: json["Name"].as_str().unwrap_or_default().to_owned(),
                air: Air::read(&json["Params"], sun, sky)?,
            });
            chances.push(number(&json, "BaseChance")?.max(0.0));
        }
        let clock = Clock::new(number(manager, "WeatherChangeIntervalMinutes")?, chances);
        let change_time = number(manager, "WeatherTransitionTime")?;
        Ok(Some(Weather {
            kinds,
            clock: clock.ok_or(Error::Unknown("time between weathers"))?,
            // Dividing by 0 would show no weather at all.
            change_time: change_time.max(f32::EPSILON),
            mist: self.mist,
            blur: self.blur,
            clouds: self.named(&manager["Clouds"]).map(|sprite| Clouds {
                picture: sprite.picture.clone(),
                middle: sprite.place,
            }),
            rain: self.rain(),
            dew: Vec::new(),
        }))
    }

    fn rain(&self) -> Option<Rain<String>> {
        let rain = self.rain.as_ref()?;
        let picture = |name: &str| Some(self.named(&rain[name])?.picture.clone());
        let source = rain["SplashingFxExtra"]["go"].as_str();
        let drips = self.sprites.iter();
        let drips = drips.filter(|sprite| source == Some(sprite.parent.as_str()));
        Some(Rain {
            drop: picture("RainEmitter")?,
            splash: picture("SplashFxHard"),
            ripple: picture("SplashFxWater"),
            drips: drips.map(|sprite| sprite.place).collect(),
        })
    }

    /// Returns the picture of the object that a component points to.
    fn named(&self, link: &Value) -> Option<&Sprite> {
        let id = link["go"].as_str()?;
        self.sprites.iter().find(|sprite| sprite.id == id)
    }
}

/// Returns the corners of a box with haze, unless it has no space.
fn mist(bounds: &Value, place: Affine3A) -> Option<[Vec3; 2]> {
    let corner = |name: &str| {
        let corner = Vec3::from_array(numbers(&bounds[name])?);
        Some(place.transform_point3(corner)).filter(|corner| corner.is_finite())
    };
    let (low, high) = corner("Mins").zip(corner("Maxs"))?;
    low.cmplt(high).all().then_some([low, high])
}

/// Returns the texture of a sprite, which is either a file or made from a picture.
fn picture(component: &Value) -> Option<&str> {
    let animations = &component["Sprite"]["data"]["Animations"];
    let texture = &animations[0]["Frames"][0]["Texture"];
    texture["compiled"].as_str().or_else(|| path(texture))
}

#[cfg(test)]
mod tests {
    use std::{env, fs, process};

    use serde_json::json;

    use super::*;
    use crate::resource::tests::file;
    use crate::weather::{Air, Change};

    fn sprite(picture: &str) -> Value {
        json!({
            "__type": "Sandbox.ParticleSpriteRenderer",
            "Sprite": { "data": { "Animations": [{ "Frames": [{ "Texture": { "Path": picture } }] }] } },
        })
    }

    fn found(manager: &Value) -> Found {
        let rain = json!({
            "__type": "Sandbox.EnvironmentSystems.Weather.FX.RainParticleController",
            "RainEmitter": { "go": "rain" }, "SplashFxHard": { "go": "gone" },
            "SplashingFxExtra": { "go": "roofs" },
        });
        let mist = json!({
            "__type": "Sandbox.VolumetricFogVolume",
            "Bounds": { "Mins": "-1,-1,-1", "Maxs": "1,1,1" },
        });
        let mut found = Found::default();
        let up = Affine3A::from_translation(Vec3::Z);
        for (component, id, parent) in [
            (manager, "weather", ""),
            (&rain, "rain", "weather"),
            (&mist, "mist", "weather"),
            (&sprite("drop.vtex"), "rain", "weather"),
            (&sprite("drop.vtex"), "roof", "roofs"),
            (&sprite("cloud.vtex"), "clouds", "weather"),
        ] {
            found.add(component, up, id, parent);
        }
        found
    }

    #[test]
    fn reads_the_weather_that_a_scene_names() {
        let folder = env::temp_dir().join(format!("lycan_map-weather-{}", process::id()));
        fs::create_dir_all(&folder).unwrap();
        let color = "0.5,0.5,0.5,1";
        let mut rain = json!({ "Name": "rain", "BaseChance": 1, "Params": {
            "SunLightColorMultiplier": color, "SunAmbientColorMultiplier": color,
            "MaxClouds": 50, "CloudsColor1": color, "CloudsColor2": color,
            "VolumeFogStrength": 0.05, "VolumeFogTint": "3,3,3,1", "SunFog": 2,
            "FogStart": 0, "FogEnd": 200_000, "FogFalloff": 3, "FogTint": color, "RainRate": 500,
        }});
        let write = |json: &Value| {
            let bytes = file(&[("DATA", json.to_string().as_bytes())], b"");
            fs::write(folder.join("rain.wth_c"), bytes).unwrap();
        };
        let folders = Folders::only(folder.clone());
        let manager = json!({
            "__type": "Sandbox.EnvironmentSystems.Weather.WeatherManager",
            "BaseSunLightColor": "2,2,2,1", "BaseSunAmbientColor": "1,1,1,1",
            "Weather": [{ "Path": "rain.wth" }], "Clouds": { "go": "clouds" },
            "WeatherChangeIntervalMinutes": 10, "WeatherTransitionTime": 5,
        });

        write(&rain);
        let weather = found(&manager).read(&folders).unwrap().unwrap();
        rain["Params"]["SunFog"] = Value::Null;
        write(&rain);
        let broken = found(&manager).read(&folders);
        fs::remove_dir_all(&folder).unwrap();
        let gone = found(&manager).read(&folders);

        assert!(matches!(broken, Err(Error::Missing("SunFog"))));
        assert!(matches!(gone, Err(Error::Missing("weather"))));
        assert!(Found::default().read(&folders).unwrap().is_none());
        let air = weather.air(&Change::default());
        let expected = (Vec3::ONE, 50.0, 500.0);
        assert_eq!((air.sun_color, air.clouds, air.rain), expected);
        assert_eq!(
            weather.mist,
            Some([Vec3::new(-1.0, -1.0, 0.0), Vec3::new(1.0, 1.0, 2.0)])
        );
        assert_eq!(weather.clouds.as_ref().unwrap().picture, "cloud.vtex");
        let rain = weather.rain.as_ref().unwrap();
        assert_eq!((rain.drop.as_str(), &rain.splash), ("drop.vtex", &None));
        assert_eq!(rain.drips, [Vec3::Z]);

        // Without its picture, rain can't be shown.
        let weather = weather.with(|name| (name == "cloud.vtex").then_some(7));
        assert_eq!(weather.clouds.unwrap().picture, 7);
        assert_eq!(weather.rain, None);
        assert_eq!(weather.kinds[0].air, Air { ..air });
    }
}
