//! Reads the file of a material, and prepares meshes for it.

use glam::{Vec2, Vec3, Vec4Swizzles};

use super::settings::Settings;
use super::{Bank, Fuzz, Kind, Material, Varied, Water, fur, glass, plant, standard};
use crate::error::Error;
use crate::folders::Folders;
use crate::mesh::Mesh;

/// Is how much water hides what is in it.
const WATER: f32 = 0.6;

/// Is a material as it is in its file.
#[derive(Debug, PartialEq)]
pub(crate) struct Paint {
    pub(crate) material: Material<String>,
    /// Is how often the texture repeats.
    repeat: Vec2,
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
        let color = settings.color("BaseColor").unwrap_or(Vec3::ONE);
        let base = Material {
            color: color.extend(1.0).to_array(),
            texture: settings.texture("g_tMainTex"),
            is_two_sided: settings.is_on("F_RENDER_BACKFACES"),
            casts_shadow: !settings.is_on("F_DO_NOT_CAST_SHADOWS"),
            ..Material::default()
        };
        let mut repeat = Vec2::ONE;
        let material = match settings.shader() {
            // These are only on animals.
            "insect_wings" => return Ok(None),
            "foliage_grass" => plant::read(&settings, base),
            "foliage_shell_textured" => match Fuzz::read(&settings) {
                Some(fuzz) => Material {
                    kind: Kind::Fuzz(fuzz),
                    ..base
                },
                None => return Ok(None),
            },
            "lit_clamped" | "toon_lit" => Material {
                cutout: settings.float("g_flClipThreshold"),
                brightest: Some(settings.float_or("g_flMaxLitValue", 1.0)),
                ..base
            },
            "fur" => fur::read(&settings, folders, base),
            "river" => water(&settings, base),
            "glass" => glass::read(&settings, base),
            "terrain_vertex_blended" => bank(&settings, folders, base),
            "colorvarients" => varied(&settings, base),
            _ => {
                if let Some(scale) = settings.vector("g_vTexCoordScale") {
                    repeat = scale.xy();
                }
                standard::read(&settings, base)
            }
        };
        Ok(Some(Paint { material, repeat }))
    }

    /// Prepares a mesh for this material.
    pub(crate) fn dress(&self, mesh: &mut Mesh) {
        // The other shaders of the game don't look at the colors of corners.
        if matches!(self.material.kind, Kind::Plain | Kind::Varied(_)) {
            mesh.remove_colors();
        }
        // Only bumps need to know where the texture goes.
        if self.material.bumps.is_none() && !matches!(self.material.kind, Kind::Bank(_)) {
            mesh.remove_tangents();
        }
        mesh.repeat_texture(self.repeat);
    }
}

fn water(settings: &Settings, material: Material<String>) -> Material<String> {
    let color = |name| settings.color(name).unwrap_or(Vec3::ONE);
    let middle = color("DeepColor").midpoint(color("ShallowColor"));
    let water = Water::read(settings).map(Box::new);
    Material {
        color: middle.extend(WATER).to_array(),
        texture: None,
        casts_shadow: false,
        kind: water.map_or(Kind::Plain, Kind::Water),
        ..material
    }
}

fn bank(settings: &Settings, folders: &Folders, material: Material<String>) -> Material<String> {
    let bank = Bank::read(settings, folders).map(Box::new);
    Material {
        color: [1.0; 4],
        kind: bank.map_or(Kind::Plain, Kind::Bank),
        ..material
    }
}

fn varied(settings: &Settings, material: Material<String>) -> Material<String> {
    let color = settings.color("g_vTintColor").unwrap_or(Vec3::ONE);
    Material {
        color: color.extend(1.0).to_array(),
        texture: settings.texture("g_tColor"),
        kind: Varied::read(settings).map_or(Kind::Plain, Kind::Varied),
        ..material
    }
}

/// Returns the name of the texture of a sky.
pub(crate) fn sky(folders: &Folders, name: &str) -> Result<String, Error> {
    let texture = Settings::open(folders, name)?.texture("g_tSkyTexture");
    texture.ok_or(Error::Missing("texture"))
}

#[cfg(test)]
mod tests {
    use std::{env, fs, process};

    use glam::Vec4;
    use serde_json::{Value, json};

    use super::*;
    use crate::kv3::tests::write;
    use crate::material::Fur;
    use crate::mesh::Corners;
    use crate::resource::tests::{Packing, file};

    /// Reads a material with these settings.
    fn read(name: &str, settings: &Value) -> Option<Paint> {
        let folder = env::temp_dir().join(format!("lycan_map-{name}-{}", process::id()));
        fs::create_dir_all(&folder).unwrap();
        let bytes = file(&[("DATA", &write(settings, Packing::Packed))], b"");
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
    fn only_the_standard_shader_lets_the_sun_shine_in_dark_corners() {
        let [standard, clamped] = ["standard", "lit_clamped"].map(|shader| {
            let settings = json!({
                "m_shaderName": format!("shaders/{shader}.shader"),
                "m_textureParams": [{ "m_name": "g_tNormal", "m_pValue": "a.vtex" }],
            });
            read(&format!("corners-{shader}"), &settings)
                .unwrap()
                .material
        });
        assert_eq!([standard.shine_shade, clamped.shine_shade], [0.0, 1.0]);
        let bumps = standard.bumps.unwrap();
        assert_eq!((bumps.texture.as_str(), bumps.power), ("a.vtex", 1.0));
    }

    #[test]
    fn glass_is_never_thinner_than_air() {
        let settings = json!({
            "m_shaderName": "shaders/glass.shader",
            "m_floatParams": [{ "m_name": "g_flRefractionStrength", "m_flValue": 0.0 }],
            "m_vectorParams": [{ "m_name": "TextureRoughness", "m_value": [0.25, 0.25, 0.25, 0.0] }],
        });
        let material = read("glass", &settings).unwrap().material;
        let Kind::Glass(glass) = material.kind else {
            panic!("{:?} is no glass", material.kind);
        };
        assert_eq!((glass.refraction, material.roughness), (1.0, 0.25));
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
        let corners = Corners {
            positions: vec![Vec3::ZERO],
            normals: vec![Vec3::Z],
            tangents: vec![Vec4::X],
            uvs: vec![Vec2::ONE],
            colors: vec![Vec4::ONE],
            ..Corners::default()
        };
        let mut mesh = Mesh::new(corners, Vec::new());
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
        let corners = mesh.corners();
        assert_eq!(corners.colors.len(), 1);
        assert_eq!(corners.uvs, [Vec2::new(2.0, 3.0)]);
        Paint::default().dress(&mut mesh);
        assert!(mesh.corners().colors.is_empty());
    }
}
