//! Reads materials, whose shaders are rebuilt in a simpler form.

use glam::{Vec2, Vec3, Vec4, Vec4Swizzles};
use serde_json::Value;

use crate::find::Folders;
use crate::kv3;
use crate::model::Mesh;
use crate::resource::{Error, Resource};
use crate::texture;
use crate::water::Water;

/// Says how the surface of a mesh looks.
#[derive(Clone, Debug, PartialEq)]
pub struct Material {
    /// Is a linear color that is multiplied with the texture, and how much it covers.
    pub color: [f32; 4],
    /// Is the number of the texture, if there is one.
    pub texture: Option<usize>,
    /// Is how much a pixel of the texture has to cover to be seen at all.
    pub cutout: Option<f32>,
    /// Says whether it is seen from behind too.
    pub is_two_sided: bool,
    /// Says whether it reflects light, and does not only have a color.
    pub is_shiny: bool,
    /// Says how it flows if it is water, for which the color is only a simpler form.
    pub water: Option<Water>,
}

/// Is a material as it is in its file.
#[derive(Debug, PartialEq)]
pub(crate) struct Paint {
    pub(crate) color: Vec4,
    pub(crate) texture: Option<String>,
    pub(crate) cutout: Option<f32>,
    pub(crate) is_two_sided: bool,
    pub(crate) is_shiny: bool,
    pub(crate) water: Option<Water<String>>,
    /// Is how often the texture repeats.
    repeat: Vec2,
    dress: Dress,
}

/// Says how the colors of corners are found.
#[derive(Debug, PartialEq)]
enum Dress {
    /// Has the same color everywhere.
    Plain,
    /// Changes to a color from the top of the texture to its end.
    Fade { color: Vec3, power: f32 },
    /// Mixes four colors by the colors that corners have in the file.
    Mix { layers: [Vec3; 4], sharpness: f32 },
}

/// Is the color of earth, for materials that are missing in the files of the map.
const MISSING: Vec4 = Vec4::new(0.13, 0.09, 0.05, 1.0);
/// Is how much water hides what is in it.
const WATER: f32 = 0.6;
/// Is how much glass hides what is behind it.
const GLASS: f32 = 0.35;

impl Default for Paint {
    fn default() -> Self {
        Paint {
            color: MISSING,
            texture: None,
            cutout: None,
            is_two_sided: false,
            is_shiny: true,
            water: None,
            repeat: Vec2::ONE,
            dress: Dress::Plain,
        }
    }
}

impl Paint {
    /// Reads a material, or returns nothing for one that can't be shown.
    pub(crate) fn read(folders: &Folders, name: &str) -> Result<Option<Paint>, Error> {
        let settings = Settings::open(folders, name)?;
        let shader = settings.0["m_shaderName"].as_str().unwrap_or_default();
        let shader = shader.rsplit('/').next().unwrap_or_default();
        let is_on = |name| settings.is_on(name);
        let float = |name| settings.float(name);
        let color = |name: &str| settings.color(name).unwrap_or(Vec3::ONE);
        let paint = Paint {
            color: color("BaseColor").extend(1.0),
            texture: settings.texture("g_tMainTex"),
            is_two_sided: is_on("F_RENDER_BACKFACES"),
            ..Paint::default()
        };
        // shortcut: wind, fur and blended edges are left out, until someone misses them.
        Ok(Some(match shader.split('.').next().unwrap_or_default() {
            // These are the fuzz on moss, and wings.
            "foliage_shell_textured" | "insect_wings" => return Ok(None),
            "foliage_grass" => Paint {
                color: (color("BaseColor") * color("Tint")).extend(1.0),
                cutout: float("g_flClipThreshold"),
                dress: Dress::Fade {
                    color: color("GradientColor"),
                    power: float("g_flGradientPower").unwrap_or(1.0),
                },
                ..paint
            },
            "lit_clamped" | "toon_lit" => Paint {
                cutout: float("g_flClipThreshold"),
                ..paint
            },
            "fur" => Paint {
                texture: settings.texture("g_tBaseColor"),
                ..paint
            },
            "river" => Paint {
                color: color("DeepColor")
                    .midpoint(color("ShallowColor"))
                    .extend(WATER),
                texture: None,
                water: Water::read(&settings),
                ..paint
            },
            "glass" => Paint {
                color: color("g_flTintColor").extend(GLASS),
                texture: None,
                ..paint
            },
            "terrain_vertex_blended" => Paint {
                color: Vec4::ONE,
                dress: Dress::Mix {
                    layers: ["0", "1", "2", "3"].map(|i| {
                        let texture = settings.texture(&format!("g_tLayer{i}Albedo"));
                        let average = texture.and_then(|name| mean(folders, &name).ok());
                        color(&format!("g_vLayer{i}Tint")) * average.unwrap_or(MISSING.xyz())
                    }),
                    sharpness: float("g_flBlendSharpness").unwrap_or(1.0),
                },
                ..paint
            },
            "colorvarients" => {
                let gradient = settings.texture("g_tGradientTex");
                let gradient = gradient.and_then(|name| mean(folders, &name).ok());
                Paint {
                    color: (color("g_vTintColor") * gradient.unwrap_or(Vec3::ONE)).extend(1.0),
                    texture: settings.texture("g_tColor"),
                    ..paint
                }
            }
            _ => Paint {
                color: color("g_vColorTint").extend(1.0),
                texture: settings.texture("g_tColor"),
                is_shiny: is_on("F_SPECULAR"),
                cutout: is_on("F_ALPHA_TEST")
                    .then(|| float("g_flAlphaTestReference").unwrap_or(0.5)),
                repeat: settings
                    .vector("g_vTexCoordScale")
                    .map_or(Vec2::ONE, |scale| scale.xy()),
                ..paint
            },
        }))
    }

    /// Prepares a mesh for this material.
    pub(crate) fn dress(&self, mesh: &mut Mesh) {
        match self.dress {
            Dress::Plain => mesh.colors.clear(),
            Dress::Fade { color, power } => {
                let fade = |uv: &Vec2| Vec3::ONE.lerp(color, uv.y.max(0.0).powf(power).min(1.0));
                mesh.colors = mesh.uvs.iter().map(|uv| fade(uv).extend(1.0)).collect();
            }
            Dress::Mix { layers, sharpness } => {
                for color in &mut mesh.colors {
                    let shares = color.max(Vec4::ZERO).powf(sharpness);
                    let others = shares.xyz() / shares.xyz().element_sum().max(1e-4);
                    let shares = (others * (1.0 - shares.w)).extend(shares.w).to_array();
                    let mixed: Vec3 = layers
                        .iter()
                        .zip(shares)
                        .map(|(layer, share)| layer * share)
                        .sum();
                    *color = mixed.extend(1.0);
                }
            }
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

    /// Returns a color, which is not linear in the file.
    pub(crate) fn color(&self, name: &str) -> Option<Vec3> {
        self.vector(name)
            .map(|color| Vec3::from_array(color.xyz().to_array().map(linear)))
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
    fn grass_fades_along_its_texture() {
        let paint = read(
            "grass",
            &json!({
                "m_shaderName": "shaders/foliage_grass.shader",
                "m_intParams": [{ "m_name": "F_RENDER_BACKFACES", "m_nValue": 1 }],
                "m_floatParams": [{ "m_name": "g_flGradientPower", "m_flValue": 2.0 }],
                "m_textureParams": [{ "m_name": "g_tMainTex", "m_pValue": "a.vtex" }],
                "m_vectorParams": [
                    { "m_name": "BaseColor", "m_value": [1.0, 0.0, 1.0, 0.0] },
                    { "m_name": "GradientColor", "m_value": [0.0, 0.0, 0.0, 0.0] },
                ],
            }),
        );
        let paint = paint.unwrap();
        assert_eq!(paint.color, Vec4::new(1.0, 0.0, 1.0, 1.0));
        assert_eq!(paint.texture.as_deref(), Some("a.vtex"));
        assert!(paint.is_two_sided);
        let mut mesh = Mesh {
            uvs: vec![Vec2::ZERO, Vec2::new(0.0, 0.5), Vec2::ONE],
            ..Mesh::default()
        };
        paint.dress(&mut mesh);
        let shades: Vec<f32> = mesh.colors.iter().map(|color| color.x).collect();
        assert_eq!(shades, [1.0, 0.75, 0.0]);
    }

    #[test]
    fn fuzz_is_left_out() {
        let settings = json!({ "m_shaderName": "a/foliage_shell_textured.shader" });
        assert_eq!(read("fuzz", &settings), None);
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
            read(&format!("water-{count}"), &settings).unwrap()
        });
        let water = full.water.unwrap();
        assert_eq!((water.look.depth, water.flow), (10.0, None));
        assert_eq!(less.water, None);
        assert_eq!(less.color, Vec3::ONE.extend(WATER));
    }

    #[test]
    fn layers_mix_by_the_colors_of_corners() {
        let layers = [Vec3::X, Vec3::Y, Vec3::Z, Vec3::ONE];
        let paint = Paint {
            dress: Dress::Mix {
                layers,
                sharpness: 1.0,
            },
            ..Paint::default()
        };
        let mut mesh = Mesh {
            colors: vec![Vec4::new(0.5, 0.5, 0.0, 0.0), Vec4::W],
            ..Mesh::default()
        };
        paint.dress(&mut mesh);
        assert_eq!(mesh.colors, [Vec4::new(0.5, 0.5, 0.0, 1.0), Vec4::ONE]);
    }
}
