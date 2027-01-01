//! Reads the file of a material, and prepares meshes for it.

use glam::{Vec2, Vec3, Vec4Swizzles};

use super::settings::Settings;
use super::{
    Bank, CUTOUT, Face, Fish, Fuzz, Kind, Material, Pictures, Shine, Skin, Varied, Water, fur,
    glass, plant, standard, wings,
};
use crate::error::Error;
use crate::folders::Folders;
use crate::mesh::Mesh;
use crate::texture::PICTURE;

/// Is how much water hides what is in it.
const WATER: f32 = 0.6;
/// Is the value above which the game takes the setting of an exempt material for true.
const EXEMPT: f32 = 0.5;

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
    ///
    /// A face can only be shown with these pictures, because its material has none.
    pub(crate) fn read(
        folders: &Folders,
        name: &str,
        face: Option<&Pictures<String>>,
    ) -> Result<Option<Paint>, Error> {
        if name.ends_with(PICTURE) {
            return Ok(Some(picture(name)));
        }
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
            "insect_wings" => wings::read(&settings, base),
            "foliage_grass" => plant::read(&settings, base),
            "foliage_shell_textured" => match Fuzz::read(&settings) {
                Some(fuzz) => Material {
                    kind: Kind::Fuzz(fuzz),
                    ..base
                },
                None => return Ok(None),
            },
            "lit_clamped" | "toon_lit" => clamped(&settings, base),
            "toon_lit_mouse" => Material {
                kind: Skin::read(&settings).map_or(Kind::Plain, Kind::Skin),
                ..clamped(&settings, base)
            },
            "toon_lit_fish" => Material {
                kind: Kind::Fish(Fish::read(&settings)),
                brightest: None,
                ..clamped(&settings, base)
            },
            "unlitsg" => Material {
                kind: Kind::Unlit,
                ..base
            },
            "slime" => Material {
                texture: settings.texture("g_tAlbedo"),
                ..base
            },
            "toon_face" => match face {
                Some(pictures) => Material {
                    kind: Kind::Face(Box::new(Face::read(&settings, pictures.clone()))),
                    ..masked(&settings, base)
                },
                None => return Ok(None),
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
        let kind = &self.material.kind;
        if matches!(
            kind,
            Kind::Plain
                | Kind::Varied(_)
                | Kind::Skin(_)
                | Kind::Face(_)
                | Kind::Fish(_)
                | Kind::Unlit
        ) {
            mesh.remove_colors();
        }
        // Only bumps need to know where the texture goes.
        let has_bumps = match kind {
            Kind::Bank(_) => true,
            Kind::Fur(fur) => fur.bumps.is_some(),
            _ => self.material.bumps.is_some(),
        };
        if !has_bumps {
            mesh.remove_tangents();
        }
        mesh.repeat_texture(self.repeat);
    }
}

/// Returns the material of a picture that is no texture of the game.
fn picture(name: &str) -> Paint {
    Paint {
        material: Material {
            color: [1.0; 4],
            texture: Some(name.to_owned()),
            cutout: Some(CUTOUT),
            is_two_sided: true,
            casts_shadow: false,
            kind: Kind::Unlit,
            ..Material::default()
        },
        ..Paint::default()
    }
}

/// Returns a material that has holes, and only gets as bright as it says.
fn clamped(settings: &Settings, material: Material<String>) -> Material<String> {
    Material {
        cutout: Some(settings.float_or("g_flClipThreshold", CUTOUT)),
        brightest: Some(settings.float_or("g_flMaxLitValue", 1.0)),
        ..masked(settings, material)
    }
}

/// Returns a material with a mask for what it reflects.
fn masked(settings: &Settings, material: Material<String>) -> Material<String> {
    Material {
        roughness: settings.float_or("g_flRoughness", 1.0),
        shine: Some(Shine {
            mask: settings.texture("g_tSpecularMask"),
            repeats: settings.float_or("g_flSpecularMaskTiling", 1.0),
            strength: settings.float_or("g_flSpecularMultiplier", 1.0),
            power: settings.float_or("g_flSpecularPower", 1.0),
        }),
        is_exempt: settings.float_or("g_flTonemapExempt", 0.0) > EXEMPT,
        ..material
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
    use crate::material::{Fur, Tile, Wings};
    use crate::mesh::Corners;
    use crate::resource::tests::{Packing, file};
    use crate::texture::Content;

    /// Reads a material with these settings.
    fn read(name: &str, settings: &Value) -> Option<Paint> {
        read_with(name, settings, None)
    }

    /// Reads a material with these settings, and with the pictures of a face.
    fn read_with(name: &str, settings: &Value, face: Option<&Pictures<String>>) -> Option<Paint> {
        let folder = env::temp_dir().join(format!("lycan_map-{name}-{}", process::id()));
        fs::create_dir_all(&folder).unwrap();
        let bytes = file(&[("DATA", &write(settings, Packing::Packed))], b"");
        fs::write(folder.join("a.vmat_c"), bytes).unwrap();
        let paint = Paint::read(&Folders::only(folder.clone()), "a.vmat", face);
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
    fn clothes_have_holes_and_shine_even_if_nothing_says_so() {
        let simple = json!({ "m_shaderName": "shaders/lit_clamped.shader" });
        let simple = read("simple", &simple).unwrap().material;
        let shine = Shine {
            mask: None,
            repeats: 1.0,
            strength: 1.0,
            power: 1.0,
        };
        assert_eq!((simple.cutout, simple.brightest), (Some(0.5), Some(1.0)));
        assert_eq!((simple.roughness, simple.is_exempt), (1.0, false));
        assert_eq!(simple.shine, Some(shine));

        let numbers = [
            ("g_flClipThreshold", 0.25),
            ("g_flMaxLitValue", 1.75),
            ("g_flRoughness", 0.5),
            ("g_flSpecularMaskTiling", 0.0),
            ("g_flSpecularMultiplier", 3.0),
            ("g_flSpecularPower", 2.0),
            ("g_flTonemapExempt", 1.0),
        ]
        .map(|(name, value)| json!({ "m_name": name, "m_flValue": value }));
        let settings = json!({
            "m_shaderName": "shaders/lit_clamped.shader",
            // The shader looks at neither of these.
            "m_intParams": [{ "m_name": "F_ALPHA_TEST", "m_nValue": 1 }],
            "m_floatParams": numbers.into_iter().chain([
                json!({ "m_name": "g_flAlphaTestReference", "m_flValue": 0.75 }),
            ]).collect::<Vec<_>>(),
            "m_textureParams": [{ "m_name": "g_tSpecularMask", "m_pValue": "a.vtex" }],
        });
        let hair = read("hair", &settings).unwrap().material;
        let shine = Shine {
            mask: Some("a.vtex".to_owned()),
            repeats: 0.0,
            strength: 3.0,
            power: 2.0,
        };
        assert_eq!((hair.cutout, hair.brightest), (Some(0.25), Some(1.75)));
        assert_eq!((hair.roughness, hair.is_exempt), (0.5, true));
        assert_eq!(hair.shine, Some(shine));
    }

    #[test]
    fn skin_needs_to_know_where_it_is() {
        let settings = json!({
            "m_shaderName": "shaders/toon_lit_mouse.shader",
            "m_floatParams": [{ "m_name": "g_flAmbientWeight", "m_flValue": 0.75 }],
            "m_textureParams": [
                { "m_name": "g_tMainTex", "m_pValue": "a.vtex" },
                { "m_name": "g_tGradientMask", "m_pValue": "b.vtex" },
            ],
        });
        let body = read("body", &settings).unwrap().material;
        let mut textures = Vec::new();
        let known = body.with(&mut |name, content| {
            textures.push((name.clone(), content));
            Some(textures.len() - 1)
        });
        let Kind::Skin(skin) = known.kind else {
            panic!("{:?} is no skin", known.kind);
        };
        assert_eq!((skin.ambience, skin.weight), (0.75, 1.0));
        assert_eq!(skin.covers, [None; 2]);
        let mask = ("b.vtex".to_owned(), Content::Numbers);
        assert_eq!(textures[skin.mask], mask);
        let broken = body.with(&mut |name, _| (name != "b.vtex").then_some(0));
        assert_eq!(broken.kind, Kind::Plain);
    }

    #[test]
    fn a_face_is_only_shown_with_pictures() {
        let settings = json!({
            "m_shaderName": "shaders/toon_face.shader",
            "m_intParams": [{ "m_name": "F_DO_NOT_CAST_SHADOWS", "m_nValue": 1 }],
            "m_floatParams": [{ "m_name": "g_flTest", "m_flValue": 999.0 }],
        });
        assert_eq!(read("no-face", &settings), None);
        let tile = |sheet: &str| Tile {
            sheet: sheet.to_owned(),
            corner: [0.25, 0.5],
            size: [0.25; 2],
        };
        let pictures = Pictures {
            eyes: tile("eyes"),
            eye_mask: tile("eye mask"),
            irises: tile("irises"),
            extra: tile("extra"),
            mouth: tile("mouth"),
            eyebrows: tile("eyebrows"),
        };
        let paint = read_with("face", &settings, Some(&pictures));
        let paint = paint.unwrap().material;
        // It has no holes, because it is see-through.
        assert_eq!((paint.cutout, paint.casts_shadow), (None, false));
        let mut numbers = Vec::new();
        let known = paint.with(&mut |name, content| {
            numbers.extend((content == Content::Numbers).then(|| name.clone()));
            Some(name.len())
        });
        assert_eq!(numbers, ["eye mask"]);
        let Kind::Face(face) = known.kind else {
            panic!("{:?} is no face", known.kind);
        };
        assert_eq!((face.extra_weight, face.threshold), (999.0, 0.5));
        assert_eq!(
            (face.pictures.mouth.sheet, face.pictures.eyebrows.sheet),
            (5, 8)
        );
        assert_eq!(face.pictures.irises.corner, [0.25, 0.5]);
        // Without one of them, it is nowhere to be seen.
        let broken = paint.with(&mut |name, _| (name != "mouth").then_some(0));
        assert_eq!((broken.kind, broken.color[3]), (Kind::Plain, 0.0));
    }

    #[test]
    fn only_see_through_materials_look_at_their_opacity() {
        let [solid, lens] = [0, 1].map(|is_on| {
            let settings = json!({
                "m_shaderName": "shaders/standard.shader",
                "m_intParams": [{ "m_name": "F_TRANSLUCENT", "m_nValue": is_on }],
                "m_floatParams": [{ "m_name": "g_flOpacityScale", "m_flValue": 0.25 }],
            });
            read(&format!("lens-{is_on}"), &settings).unwrap().material
        });
        assert_eq!([solid.color[3], lens.color[3]], [1.0, 0.25]);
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

    /// Returns a single corner that has everything.
    fn corners() -> Corners {
        Corners {
            positions: vec![Vec3::ZERO],
            normals: vec![Vec3::Z],
            tangents: vec![Vec4::X],
            uvs: vec![Vec2::ONE],
            colors: vec![Vec4::ONE],
            ..Corners::default()
        }
    }

    #[test]
    fn wings_keep_the_colors_that_tell_their_copies_apart() {
        let settings = json!({
            "m_shaderName": "shaders/insect_wings.shader",
            "m_textureParams": [{ "m_name": "g_tBaseColor", "m_pValue": "wing.vtex" }],
            "m_floatParams": [{ "m_name": "g_flTrailLength", "m_flValue": 0.75 }],
        });
        let paint = read("wings", &settings).unwrap();
        let wings = Wings {
            speed: 20.0,
            trail: 0.75,
            strength: 1.0,
        };
        assert_eq!(paint.material.kind, Kind::Wings(wings));
        assert_eq!(paint.material.texture.as_deref(), Some("wing.vtex"));
        assert!(!paint.material.casts_shadow);
        let mut mesh = Mesh::new(corners(), Vec::new());
        paint.dress(&mut mesh);
        assert!(!mesh.corners().colors.is_empty());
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
    fn fur_reads_its_wind() {
        let wind = |push: f32| {
            let settings = json!({
                "m_shaderName": "shaders/fur.shader",
                "m_floatParams": [
                    { "m_name": "g_flWind", "m_flValue": push },
                    { "m_name": "g_flWindFreq", "m_flValue": 0.5 },
                ],
                "m_textureParams": [
                    { "m_name": "g_tFurNoise", "m_pValue": "noise.vtex" },
                    { "m_name": "g_tNormal", "m_pValue": "bumps.vtex" },
                ],
            });
            match read("fur", &settings).unwrap().material.kind {
                Kind::Fur(fur) => fur,
                other => panic!("{other:?} is no fur"),
            }
        };
        let fur = wind(2.0);
        assert_eq!(fur.bumps.as_deref(), Some("bumps.vtex"));
        let breeze = fur.breeze.unwrap();
        assert_eq!((breeze.push, breeze.repeats, breeze.pace), (2.0, 0.5, 0.36));
        assert_eq!(wind(0.0).breeze, None);
    }

    #[test]
    fn only_some_materials_need_the_colors_of_corners() {
        let mut mesh = Mesh::new(corners(), Vec::new());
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
            bumps: Some(String::new()),
            breeze: None,
        });
        paint.dress(&mut mesh);
        let corners = mesh.corners();
        assert_eq!((corners.colors.len(), corners.tangents.len()), (1, 1));
        assert_eq!(corners.uvs, [Vec2::new(2.0, 3.0)]);
        Paint::default().dress(&mut mesh);
        assert!(mesh.corners().colors.is_empty());
    }
}
