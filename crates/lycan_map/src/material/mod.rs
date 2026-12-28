//! Reads materials, and what the shaders of the game need to know about them.

pub(crate) mod water;

use glam::{Vec2, Vec3, Vec4, Vec4Swizzles};
use serde_json::Value;

use self::water::Water;
use crate::folders::Folders;
use crate::kv3;
use crate::model::Mesh;
use crate::resource::{Error, Resource};
use crate::texture::{self, Content};

/// Says how the surface of a mesh looks, with numbers of textures.
#[derive(Clone, Debug, PartialEq)]
pub struct Material<T = usize> {
    /// Is a linear color that is multiplied with the texture, and how much it covers.
    pub color: [f32; 4],
    /// Has its colors, if there is a texture for them.
    pub texture: Option<T>,
    /// Is how much a pixel of the texture has to cover to be seen at all.
    pub cutout: Option<f32>,
    /// Says whether it is seen from behind too.
    pub is_two_sided: bool,
    /// Says whether it keeps the sun from what is behind it.
    pub casts_shadow: bool,
    /// Says whether it reflects light, and does not only have a color.
    pub is_shiny: bool,
    /// Is how much it blurs what it reflects from 0 to 1, if no bumps say it.
    pub roughness: f32,
    /// Is how much it reflects like metal from 0 to 1.
    pub metalness: f32,
    /// Are its bumps, if it has any.
    pub bumps: Option<Bumps<T>>,
    /// Says how much light arrives in dark corners.
    pub shade: Option<T>,
    /// Is how much dark corners also keep the light of the sun away, from 0 to 1.
    pub sun_shade: f32,
    /// Is the brightest it can look, if it has a limit.
    pub brightest: Option<f32>,
    /// Says what else the game does with it.
    pub kind: Kind<T>,
}

/// Is a texture with bumps.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bumps<T = usize> {
    /// Has the direction folded into two numbers, and the roughness in the third one.
    pub texture: T,
    /// Is the power by which the roughness is raised.
    pub power: f32,
}

/// Says which shader of the game a material has.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind<T = usize> {
    /// Has nothing special.
    Plain,
    /// Is grass, a leaf or another plant in the wind.
    Plant(Plant<T>),
    /// Is a flower that has another color in each place.
    Varied(Varied<T>),
    /// Is the fuzz on moss, which has many layers with holes above each other.
    Fuzz(Fuzz<T>),
    /// Is fur, which has such layers too.
    Fur(Fur<T>),
    /// Is the bank of a river, where corners mix four textures by their colors.
    Bank(Box<Bank<T>>),
    /// Is water, for which the color of the material is only a simpler form.
    Water(Box<Water<T>>),
}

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

/// Says how the color of a flower depends on where it stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Varied<T = usize> {
    /// Has all colors from left to right.
    pub colors: T,
    /// Says which color each place has.
    pub noise: T,
    /// Is how often the noise repeats in 1000 inches.
    pub repeats: f32,
    /// Moves the noise in inches.
    pub offset: [f32; 2],
    /// Is how much flowers beside each other differ.
    pub randomness: f32,
}

/// Says how the fuzz on moss looks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fuzz<T = usize> {
    /// Is how long the strands are.
    pub heights: T,
    /// Is how often both textures repeat.
    pub repeats: f32,
    /// Is how many strands there are on each side of the texture.
    pub density: f32,
    /// Is how wide each strand is.
    pub thickness: f32,
    /// Is how much thinner strands get to the outside.
    pub taper: f32,
    /// Is the shortest strand that is there at all.
    pub shortest: f32,
    /// Is how many strands end before the outside.
    pub ends: f32,
}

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
}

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

/// Is a material as it is in its file.
#[derive(Debug, PartialEq)]
pub(crate) struct Paint {
    pub(crate) material: Material<String>,
    /// Is how often the texture repeats.
    repeat: Vec2,
}

/// Is the color of earth, for materials that are missing in the files of the map.
const MISSING: [f32; 4] = [0.13, 0.09, 0.05, 1.0];
/// Is how much water hides what is in it.
const WATER: f32 = 0.6;
/// Is how much glass hides what is behind it.
const GLASS: f32 = 0.35;
/// Is how much of a plant is cut out, if its file does not say it.
const CUTOUT: f32 = 0.5;

impl Default for Material<String> {
    fn default() -> Self {
        Material {
            color: MISSING,
            texture: None,
            cutout: None,
            is_two_sided: false,
            casts_shadow: true,
            is_shiny: true,
            roughness: 1.0,
            metalness: 0.0,
            bumps: None,
            shade: None,
            sun_shade: 0.0,
            brightest: None,
            kind: Kind::Plain,
        }
    }
}

impl<T: Clone> Material<T> {
    /// Replaces all textures, and leaves out what needs one without a replacement.
    pub(crate) fn with<U>(&self, find: &mut impl FnMut(&T, Content) -> Option<U>) -> Material<U> {
        Material {
            color: self.color,
            texture: self
                .texture
                .as_ref()
                .and_then(|name| find(name, Content::Colors)),
            cutout: self.cutout,
            is_two_sided: self.is_two_sided,
            casts_shadow: self.casts_shadow,
            is_shiny: self.is_shiny,
            roughness: self.roughness,
            metalness: self.metalness,
            bumps: self.bumps.as_ref().and_then(|bumps| {
                Some(Bumps {
                    texture: find(&bumps.texture, Content::Numbers)?,
                    power: bumps.power,
                })
            }),
            shade: self
                .shade
                .as_ref()
                .and_then(|name| find(name, Content::Numbers)),
            sun_shade: self.sun_shade,
            brightest: self.brightest,
            kind: self.kind.with(find).unwrap_or(Kind::Plain),
        }
    }
}

impl<T: Clone> Kind<T> {
    fn with<U>(&self, find: &mut impl FnMut(&T, Content) -> Option<U>) -> Option<Kind<U>> {
        Some(match self {
            Kind::Plain => Kind::Plain,
            Kind::Plant(plant) => Kind::Plant(Plant {
                bottom: plant.bottom,
                bottom_power: plant.bottom_power,
                wind_color: plant.wind_color,
                texture_weight: plant.texture_weight,
                wind: plant.wind.as_ref().and_then(|wind| wind.with(find)),
            }),
            Kind::Varied(varied) => Kind::Varied(Varied {
                colors: find(&varied.colors, Content::Colors)?,
                noise: find(&varied.noise, Content::Numbers)?,
                repeats: varied.repeats,
                offset: varied.offset,
                randomness: varied.randomness,
            }),
            Kind::Fuzz(fuzz) => Kind::Fuzz(Fuzz {
                heights: find(&fuzz.heights, Content::Numbers)?,
                repeats: fuzz.repeats,
                density: fuzz.density,
                thickness: fuzz.thickness,
                taper: fuzz.taper,
                shortest: fuzz.shortest,
                ends: fuzz.ends,
            }),
            Kind::Fur(fur) => Kind::Fur(Fur {
                noise: find(&fur.noise, Content::Numbers)?,
                repeats: fur.repeats,
                darkness: fur.darkness,
                rim: fur.rim,
                rim_power: fur.rim_power,
                rim_width: fur.rim_width,
                shortest: fur.shortest,
                is_curved: fur.is_curved,
            }),
            Kind::Bank(bank) => {
                let mut layer = |i: usize| bank.layers[i].with(find);
                Kind::Bank(Box::new(Bank {
                    layers: [layer(0)?, layer(1)?, layer(2)?, layer(3)?],
                    sharpness: bank.sharpness,
                }))
            }
            Kind::Water(water) => {
                let water = Water::clone(water).with(|name| find(&name, Content::Numbers))?;
                Kind::Water(Box::new(water))
            }
        })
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

impl Default for Paint {
    fn default() -> Self {
        Paint {
            material: Material::default(),
            repeat: Vec2::ONE,
        }
    }
}

impl Paint {
    /// Reads a material, or returns nothing for one that can't be shown.
    pub(crate) fn read(folders: &Folders, name: &str) -> Result<Option<Paint>, Error> {
        let settings = Settings::open(folders, name)?;
        let shader = settings.0["m_shaderName"].as_str().unwrap_or_default();
        let shader = shader.rsplit('/').next().unwrap_or_default();
        let color = |name: &str| settings.color(name).unwrap_or(Vec3::ONE);
        let material = Material {
            color: color("BaseColor").extend(1.0).to_array(),
            texture: settings.texture("g_tMainTex"),
            is_two_sided: settings.is_on("F_RENDER_BACKFACES"),
            casts_shadow: !settings.is_on("F_DO_NOT_CAST_SHADOWS"),
            ..Material::default()
        };
        let mut repeat = Vec2::ONE;
        let material = match shader.split('.').next().unwrap_or_default() {
            // These are only on animals.
            "insect_wings" => return Ok(None),
            "foliage_grass" => settings.plant(material),
            "foliage_shell_textured" => match settings.fuzz() {
                Some(fuzz) => Material {
                    kind: Kind::Fuzz(fuzz),
                    ..material
                },
                None => return Ok(None),
            },
            "lit_clamped" | "toon_lit" => Material {
                cutout: settings.float("g_flClipThreshold"),
                brightest: Some(settings.float("g_flMaxLitValue").unwrap_or(1.0)),
                ..material
            },
            "fur" => settings.fur(folders, material),
            "river" => Material {
                color: color("DeepColor")
                    .midpoint(color("ShallowColor"))
                    .extend(WATER)
                    .to_array(),
                texture: None,
                casts_shadow: false,
                kind: Water::read(&settings)
                    .map_or(Kind::Plain, |water| Kind::Water(Box::new(water))),
                ..material
            },
            "glass" => Material {
                color: color("g_flTintColor").extend(GLASS).to_array(),
                texture: None,
                ..material
            },
            "terrain_vertex_blended" => Material {
                color: [1.0; 4],
                kind: settings
                    .bank(folders)
                    .map_or(Kind::Plain, |bank| Kind::Bank(Box::new(bank))),
                ..material
            },
            "colorvarients" => Material {
                color: color("g_vTintColor").extend(1.0).to_array(),
                texture: settings.texture("g_tColor"),
                kind: settings.varied().map_or(Kind::Plain, Kind::Varied),
                ..material
            },
            _ => {
                if let Some(scale) = settings.vector("g_vTexCoordScale") {
                    repeat = scale.xy();
                }
                settings.standard(material)
            }
        };
        Ok(Some(Paint { material, repeat }))
    }

    /// Prepares a mesh for this material.
    pub(crate) fn dress(&self, mesh: &mut Mesh) {
        // The other shaders of the game don't look at the colors of corners.
        if matches!(self.material.kind, Kind::Plain | Kind::Varied(_)) {
            mesh.colors.clear();
        }
        for uv in &mut mesh.uvs {
            *uv *= self.repeat;
        }
    }
}

/// Returns the name of the texture of a sky.
pub(crate) fn sky(folders: &Folders, name: &str) -> Result<String, Error> {
    let texture = Settings::open(folders, name)?.texture("g_tSkyTexture");
    texture.ok_or(Error::Missing("texture"))
}

/// Returns the average color of a texture.
fn mean(folders: &Folders, name: &str) -> Result<Vec3, Error> {
    let path = folders.path(name).ok_or(Error::Missing("texture"))?;
    texture::average(&Resource::open(&path)?).map(Vec3::from_array)
}

/// Has the settings of a material, which are lists of names and values.
pub(crate) struct Settings(Value);

impl Settings {
    fn open(folders: &Folders, name: &str) -> Result<Self, Error> {
        let path = folders.path(name).ok_or(Error::Missing("material"))?;
        Ok(Settings(kv3::read(Resource::open(&path)?.block("DATA")?)?))
    }

    fn find(&self, list: &str, value: &str, name: &str) -> Option<&Value> {
        let mut settings = self.0[list].as_array()?.iter();
        Some(&settings.find(|setting| setting["m_name"] == name)?[value])
    }

    fn number(&self, list: &str, value: &str, name: &str) -> Option<f32> {
        self.find(list, value, name)?
            .as_f64()
            .map(|number| number as f32)
    }

    pub(crate) fn is_on(&self, name: &str) -> bool {
        self.number("m_intParams", "m_nValue", name)
            .is_some_and(|on| on > 0.0)
    }

    pub(crate) fn float(&self, name: &str) -> Option<f32> {
        self.number("m_floatParams", "m_flValue", name)
    }

    pub(crate) fn texture(&self, name: &str) -> Option<String> {
        self.find("m_textureParams", "m_pValue", name)?
            .as_str()
            .map(str::to_owned)
    }

    pub(crate) fn vector(&self, name: &str) -> Option<Vec4> {
        let parts = self.find("m_vectorParams", "m_value", name)?.as_array()?;
        let part = |i: usize| parts.get(i).and_then(Value::as_f64).unwrap_or(0.0) as f32;
        Some(Vec4::new(part(0), part(1), part(2), part(3)))
    }

    fn float_or(&self, name: &str, default: f32) -> f32 {
        self.float(name).unwrap_or(default)
    }

    /// Returns a material with the shader that most things have.
    fn standard(&self, material: Material<String>) -> Material<String> {
        // Only this shader converts its color itself.
        let color = self.color("g_vColorTint").unwrap_or(Vec3::ONE);
        let color = Vec3::from_array(color.to_array().map(linear));
        Material {
            color: color.extend(1.0).to_array(),
            texture: self.texture("g_tColor"),
            is_shiny: self.is_on("F_SPECULAR"),
            cutout: self
                .is_on("F_ALPHA_TEST")
                .then(|| self.float_or("g_flAlphaTestReference", CUTOUT)),
            metalness: self.float_or("g_flMetalness", 0.0),
            bumps: self.texture("g_tNormal").map(|texture| Bumps {
                texture,
                power: self.float_or("g_flRoughnessScaleFactor", 1.0),
            }),
            shade: self.texture("g_tAmbientOcclusion"),
            sun_shade: self.float_or("g_flAmbientOcclusionDirectDiffuse", 0.0),
            ..material
        }
    }

    /// Returns a material with the shader for plants, whose defaults are those of the game.
    fn plant(&self, material: Material<String>) -> Material<String> {
        let color = |name: &str, default| self.color(name).unwrap_or(default);
        let green = |other| Vec3::new(other, 1.0, other);
        let tint = color("Tint", Vec3::ONE);
        let direction = self.vector("g_vWindDir").unwrap_or(Vec4::NEG_X);
        let middle = self.vector("g_flWindMaskCenter").unwrap_or(Vec4::ZERO);
        let textures = self.texture("g_tMainNoiseTex");
        let textures = textures.zip(self.texture("g_tWindMask"));
        let wind = textures.map(|(noise, mask)| Wind {
            noise,
            mask,
            direction: direction.xy().to_array(),
            speed: self.float_or("g_flWindNoiseSpeed", 2.0),
            size: self.float_or("g_flWindNoiseTiling", 0.004_812_657_4),
            push: self.float_or("g_flWindPushStrength", 100.0),
            flutter_speed: self.float_or("g_flFlutterNoiseSpeed", 2.536_656),
            flutter_size: self.float_or("g_flFlutterNoiseTiling", 0.001_770_385_8),
            flutter: self.float_or("g_flFlutterPushStrength", 0.1),
            mask_middle: middle.xy().to_array(),
            mask_size: self.float_or("g_flWindMaskSize", 1000.0),
            mask_strength: self.float_or("g_flWindMaskStrength", 10.0),
            delay: self.float_or("g_flPhaseOffsetStrength", 1.0),
        });
        Material {
            color: (color("BaseColor", green(0.2)) * tint)
                .extend(1.0)
                .to_array(),
            cutout: Some(self.float_or("g_flClipThreshold", CUTOUT)),
            kind: Kind::Plant(Plant {
                bottom: color("GradientColor", Vec3::ZERO).to_array(),
                bottom_power: self.float_or("g_flGradientPower", 1.0),
                wind_color: (color("WindColor", green(0.5)) * tint).to_array(),
                texture_weight: self.float_or("g_flTexWeight", 1.0),
                wind,
            }),
            ..material
        }
    }

    fn fuzz(&self) -> Option<Fuzz<String>> {
        Some(Fuzz {
            heights: self.texture("g_tHeightMask")?,
            repeats: self.float_or("g_flTexTiling", 1.0),
            density: self.float("g_flDensity")?,
            thickness: self.float_or("g_flThickness", 1.0),
            taper: self.float_or("g_flLengthTaper", 0.0),
            shortest: self.float_or("g_flClipThreshold", 0.0),
            ends: self.float_or("g_flLengthClip", 1.0),
        })
    }

    fn fur(&self, folders: &Folders, material: Material<String>) -> Material<String> {
        let average = |name: &str, default| {
            let color = self
                .texture(name)
                .and_then(|name| mean(folders, &name).ok());
            color.map_or(default, |color| color.x)
        };
        let kind = self.texture("g_tFurNoise").map(|noise| {
            Kind::Fur(Fur {
                noise,
                repeats: self.float_or("g_flNoiseTiling", 1.0),
                darkness: self.float_or("g_flNoiseAlbedoMultiply", 0.0),
                rim: self.color("g_vRimColour").unwrap_or(Vec3::ZERO).to_array(),
                rim_power: self.float_or("g_flRimPower", 1.0),
                rim_width: self.float_or("g_flRimFudge", 0.01),
                shortest: self.float_or("g_flMinClipFudge", 0.0),
                is_curved: self.is_on("g_bSrgbToLinearColorSpace"),
            })
        });
        Material {
            // The texture already has the color of the material.
            color: [1.0; 4],
            texture: self.texture("g_tBaseColor"),
            roughness: average("g_tRoughness", 1.0),
            metalness: average("g_tMetalness", 0.0),
            kind: kind.unwrap_or(Kind::Plain),
            ..material
        }
    }

    fn varied(&self) -> Option<Varied<String>> {
        let offset = self.vector("g_vNoiseOffset").unwrap_or(Vec4::ZERO);
        Some(Varied {
            colors: self.texture("g_tGradientTex")?,
            noise: self.texture("g_tNoiseTex")?,
            repeats: self.float_or("g_flNoiseTiling", 1.0),
            offset: offset.xy().to_array(),
            randomness: self.float_or("g_flNoiseRandomness", 0.0),
        })
    }

    fn bank(&self, folders: &Folders) -> Option<Bank<String>> {
        let layer = |i: usize| {
            let roughness = self.texture(&format!("g_tLayer{i}Roughness"));
            let roughness = roughness.and_then(|name| mean(folders, &name).ok());
            let color = self.color(&format!("g_vLayer{i}Tint"));
            Some(BankLayer {
                colors: self.texture(&format!("g_tLayer{i}Albedo"))?,
                bumps: self.texture(&format!("g_tLayer{i}Normal"))?,
                color: color.unwrap_or(Vec3::ONE).to_array(),
                repeats: self.float_or(&format!("g_flLayer{i}Tiling"), 1.0),
                // One number is enough while no bank has wet and dry places in a texture.
                roughness: roughness.map_or(1.0, |color| color.x),
            })
        };
        Some(Bank {
            layers: [layer(0)?, layer(1)?, layer(2)?, layer(3)?],
            sharpness: self.float_or("g_flBlendSharpness", 1.0),
        })
    }

    /// Returns a color as it is in the file, which most shaders of the game take for linear.
    pub(crate) fn color(&self, name: &str) -> Option<Vec3> {
        self.vector(name).map(|color| color.xyz())
    }
}

/// Returns how much light a part of a color stands for.
fn linear(value: f32) -> f32 {
    match value <= 0.040_45 {
        true => value / 12.92,
        false => ((value + 0.055) / 1.055).powf(2.4),
    }
}

#[cfg(test)]
mod tests {
    use std::{env, fs, process};

    use serde_json::json;

    use super::*;
    use crate::kv3::tests::write;
    use crate::resource::tests::file;

    /// Reads a material with these settings.
    fn read(name: &str, settings: &Value) -> Option<Paint> {
        let folder = env::temp_dir().join(format!("lycan_map-{name}-{}", process::id()));
        fs::create_dir_all(&folder).unwrap();
        let bytes = file(&[("DATA", &write(settings, true))], b"");
        fs::write(folder.join("a.vmat_c"), bytes).unwrap();
        let paint = Paint::read(&Folders::only(folder.clone()), "a.vmat");
        fs::remove_dir_all(folder).unwrap();
        paint.unwrap()
    }

    #[test]
    fn plants_have_the_defaults_of_the_game_for_what_is_not_said() {
        let paint = read(
            "grass",
            &json!({
                "m_shaderName": "shaders/foliage_grass.shader",
                "m_intParams": [
                    { "m_name": "F_RENDER_BACKFACES", "m_nValue": 1 },
                    { "m_name": "F_DO_NOT_CAST_SHADOWS", "m_nValue": 1 },
                ],
                "m_floatParams": [{ "m_name": "g_flGradientPower", "m_flValue": 2.0 }],
                "m_textureParams": [
                    { "m_name": "g_tMainTex", "m_pValue": "a.vtex" },
                    { "m_name": "g_tMainNoiseTex", "m_pValue": "b.vtex" },
                    { "m_name": "g_tWindMask", "m_pValue": "c.vtex" },
                ],
                "m_vectorParams": [
                    { "m_name": "BaseColor", "m_value": [1.0, 0.0, 0.5, 0.0] },
                    { "m_name": "Tint", "m_value": [0.0, 1.0, 1.0, 0.0] },
                ],
            }),
        );
        let material = paint.unwrap().material;
        assert_eq!(material.color, [0.0, 0.0, 0.5, 1.0]);
        assert_eq!(material.texture.as_deref(), Some("a.vtex"));
        assert_eq!(material.cutout, Some(0.5));
        assert!(material.is_two_sided && !material.casts_shadow);
        let Kind::Plant(plant) = &material.kind else {
            panic!("{:?} is no plant", material.kind);
        };
        assert_eq!((plant.bottom, plant.bottom_power), ([0.0; 3], 2.0));
        let wind = plant.wind.as_ref().unwrap();
        assert_eq!((wind.push, wind.direction), (100.0, [-1.0, 0.0]));

        // Without the texture for the wind, it stands still.
        let still = material.with(&mut |name, _| (name != "b.vtex").then_some(0));
        let Kind::Plant(plant) = still.kind else {
            panic!("{:?} is no plant", still.kind);
        };
        assert_eq!((still.texture, plant.wind), (Some(0), None));
    }

    #[test]
    fn only_materials_with_the_switch_for_it_shine() {
        let [dull, shiny] = [0, 1].map(|on| {
            let settings = json!({
                "m_shaderName": "shaders/standard.shader",
                "m_intParams": [{ "m_name": "F_SPECULAR", "m_nValue": on }],
                "m_textureParams": [{ "m_name": "g_tNormal", "m_pValue": "a.vtex" }],
            });
            read(&format!("shine-{on}"), &settings).unwrap().material
        });
        assert!(!dull.is_shiny && shiny.is_shiny);
        let bumps = dull.bumps.unwrap();
        assert_eq!((bumps.texture.as_str(), bumps.power), ("a.vtex", 1.0));
    }

    #[test]
    fn what_lacks_a_texture_gets_simpler() {
        let fuzz = json!({ "m_shaderName": "a/foliage_shell_textured.shader" });
        assert_eq!(read("fuzz", &fuzz), None);
        let layers = (0..4).flat_map(|i| {
            ["Albedo", "Normal"].map(|name| {
                let texture = format!("{i}{name}.vtex");
                json!({ "m_name": format!("g_tLayer{i}{name}"), "m_pValue": texture })
            })
        });
        let bank = json!({
            "m_shaderName": "shaders/terrain_vertex_blended.shader",
            "m_textureParams": layers.collect::<Vec<_>>(),
        });
        let bank = read("bank", &bank).unwrap().material;
        assert!(matches!(bank.kind, Kind::Bank(_)));
        let broken = bank.with(&mut |name, _| (name != "2Normal.vtex").then_some(0));
        assert_eq!(broken.kind, Kind::Plain);
    }

    #[test]
    fn water_without_a_texture_keeps_its_simple_color() {
        let textures = ["g_tNormalMap", "g_tNormalMap2", "g_tFoamMap"];
        let [full, less] = [3, 2].map(|count| {
            let textures = textures[..count]
                .iter()
                .map(|name| json!({ "m_name": name, "m_pValue": "a.vtex" }));
            let settings = json!({
                "m_shaderName": "shaders/river.shader",
                "m_floatParams": [{ "m_name": "g_flWaterDepth", "m_flValue": 10.0 }],
                "m_textureParams": textures.collect::<Vec<_>>(),
            });
            read(&format!("water-{count}"), &settings).unwrap().material
        });
        let Kind::Water(water) = full.kind else {
            panic!("{:?} is no water", full.kind);
        };
        assert_eq!((water.look.depth, water.flow), (10.0, None));
        assert_eq!(less.kind, Kind::Plain);
        assert_eq!(less.color, [1.0, 1.0, 1.0, WATER]);
    }

    #[test]
    fn only_some_materials_need_the_colors_of_corners() {
        let mut mesh = Mesh {
            colors: vec![Vec4::ONE],
            uvs: vec![Vec2::ONE],
            ..Mesh::default()
        };
        let mut paint = Paint {
            repeat: Vec2::new(2.0, 3.0),
            ..Paint::default()
        };
        paint.material.kind = Kind::Fur(Fur {
            noise: String::new(),
            repeats: 1.0,
            darkness: 0.0,
            rim: [0.0; 3],
            rim_power: 1.0,
            rim_width: 1.0,
            shortest: 0.0,
            is_curved: false,
        });
        paint.dress(&mut mesh);
        assert_eq!((mesh.colors.len(), mesh.uvs[0]), (1, Vec2::new(2.0, 3.0)));
        Paint::default().dress(&mut mesh);
        assert!(mesh.colors.is_empty());
    }
}
