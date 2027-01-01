//! Reads characters, and everything that they can wear.

mod fish;
mod gear;
mod outfit;
mod physique;
mod prefab;
mod species;
mod sprites;
mod swing;

use glam::Affine3A;
use rayon::prelude::*;
use serde_json::Value;

pub use self::fish::{Catch, Hold};
pub use self::gear::{Grip, Thing};
use self::outfit::{Dye, Element, pictures};
pub use self::outfit::{Outfit, Worn};
pub use self::physique::{Pace, Physique, Swim, Trigger, Walk};
use self::prefab::Prefab;
pub use self::species::Species;
pub use self::sprites::Sprite;
pub use self::swing::{Lean, STEPS, Swing, Weight};
use crate::animation::Animations;
use crate::error::Error;
use crate::folders::Folders;
use crate::json::{casts_shadow, list, path, texture};
use crate::material::Material;
use crate::mesh::Mesh;
use crate::model::bones::{self, Bind, Bone, Rigged};
use crate::model::physics::{self, Ragdoll, Surface};
use crate::names::Names;
use crate::resource::Resource;
use crate::texture::{self as textures, Content, Texture};

/// Is the prefab from which the game makes all players.
const PLAYER: &str = "prefabs/mouseplayer.prefab";
/// Is the animation graph of all players.
pub(crate) const GRAPH: &str = "models/player/mouse_base.ag";
/// Is the surface of everything that names no other.
const SURFACE: &str = "surfaces/default.surface";

/// Is the component that shows a model with bones.
pub(crate) const SHOWN: &str = "Sandbox.SkinnedModelRenderer";
/// Is the component that shows a model without bones.
const PLAIN: &str = "Sandbox.ModelRenderer";
/// Is the component that knows the body, and the face of everyone who has none.
const FACE: &str = "Sandbox.CharacterCustomization._2DFaces.FaceAnimationController";
/// Is the component of a part of an outfit that is worn.
const PIECES: &str = "Sandbox.CharacterCustomization.CustomizationItemLogicSkinnedMesh";
/// Is the component of a part of an outfit that is in the face.
const ELEMENTS: &str = "Sandbox.CharacterCustomization.CustomizationItemLogicFaceElement";
/// Is the component of a part of an outfit that is a color.
const DYES: &str = "Sandbox.CharacterCustomization.CustomizationItemLogicMaterialColor";
/// Is the component of something to wear that says what it hides of the body.
const COVER: &str = "Sandbox.CharacterCustomization.CustomizationItemLogicSkinnedMeshMetaData";
/// Is the component that lets players climb.
const CLIMBING: &str = "Sandbox.Movement.MoveModeFreeClimb";

/// Has everything of which characters are made, for all of them to share.
///
/// It is not on any map, but comes with the map on which players are.
#[derive(Clone, Debug)]
pub struct Wardrobe {
    /// Says for whom it is.
    pub species: Species,
    /// Is where the body is, seen from the place at which recordings have them.
    pub place: Affine3A,
    /// Are the body, which is the first, and everything that it can wear.
    pub pieces: Vec<Piece>,
    /// Are the named places on the body, such as where a hand holds things.
    ///
    /// The one without a bone is seen from between the feet.
    /// It stays where it is on a wall while a character climbs.
    pub attachments: Vec<Bone>,
    /// Are the names of the morphs of the body, in the order of those in its corners.
    pub morphs: Vec<String>,
    /// Says how the body falls over.
    pub ragdoll: Ragdoll,
    /// Says how the body moves until then, unless that is broken.
    pub physique: Option<Physique>,
    /// Says how it moves its bones, unless that is broken.
    pub animations: Option<Animations>,
    /// Is everything that they can have in their hands.
    pub things: Vec<Thing>,
    /// Says where they have their rods, unless that is broken.
    pub grip: Option<Grip>,
    /// Are the numbers of the textures of small effects, in the order of [`Sprite::ALL`].
    pub sprites: Vec<Option<usize>>,
    /// Are the textures of all materials.
    pub textures: Vec<Texture>,
    /// Says what is left out because it is broken or missing.
    pub problems: Vec<String>,
    /// Are the materials of all pieces, without the colors of an outfit.
    materials: Vec<Material>,
    /// Are the pictures of which faces are made.
    elements: Vec<Element>,
    /// Are the ones of everyone who has no others.
    defaults: Vec<Element>,
    dyes: Vec<Dye>,
}

/// Is the body of a character, or something that it can wear.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    /// Is the part of an outfit that names it, such as `hair`, and empty for the body.
    pub slot: String,
    /// Is its name in an outfit.
    pub name: String,
    /// Are its bones.
    ///
    /// Those with the name of a bone of the body are at the same place as that one.
    /// Only the others can move on their own.
    pub bones: Vec<Bone>,
    /// Are its meshes.
    pub meshes: Vec<Skinned>,
    /// Says how some of its bones swing.
    pub swings: Vec<Swing>,
    /// Says whether it keeps the light of the sun away.
    pub casts_shadow: bool,
    /// Are the numbers of the materials of all parts of its meshes.
    materials: Vec<usize>,
    /// Is the number of a texture with what it hides, after the one of the side that it is for.
    cover: Option<(usize, usize)>,
}

/// Is a mesh that bones move.
#[derive(Clone, Debug, PartialEq)]
pub struct Skinned {
    /// Says how it follows the bones of its piece, in the order in which its corners count them.
    pub binds: Vec<Bind>,
    /// Are its parts, each of which has a material of its own.
    pub parts: Vec<Mesh>,
}

impl Piece {
    /// Creates something to wear, or a body, without files.
    #[must_use]
    pub fn new(slot: &str, name: &str, bones: Vec<Bone>, meshes: Vec<Skinned>) -> Self {
        Piece {
            slot: slot.to_owned(),
            name: name.to_owned(),
            bones,
            meshes,
            swings: Vec::new(),
            casts_shadow: true,
            materials: Vec::new(),
            cover: None,
        }
    }
}

impl Skinned {
    /// Returns a part with about this share of the triangles, if it can have far fewer.
    ///
    /// `bones` are those of the piece, and `error` is how far off places can be as a share of the size.
    #[must_use]
    pub fn simpler(&self, part: &Mesh, bones: &[Bone], share: f32, error: f32) -> Option<Mesh> {
        part.simpler(&bones::bent(part, bones, &self.binds), share, error)
    }
}

impl Wardrobe {
    /// Creates a wardrobe without files, such as for tests.
    ///
    /// The body comes first, and each piece has a material for each part of its meshes.
    #[must_use]
    pub fn new(pieces: Vec<(Piece, Vec<Material>)>) -> Self {
        let mut materials = Vec::new();
        let pieces = pieces.into_iter().map(|(mut piece, own)| {
            piece.materials = (materials.len()..materials.len() + own.len()).collect();
            materials.extend(own);
            piece
        });
        Wardrobe {
            species: Species::Mouse,
            place: Affine3A::IDENTITY,
            pieces: pieces.collect(),
            attachments: Vec::new(),
            morphs: Vec::new(),
            ragdoll: Ragdoll::default(),
            physique: None,
            animations: None,
            things: Vec::new(),
            grip: None,
            sprites: Vec::new(),
            textures: Vec::new(),
            problems: Vec::new(),
            materials,
            elements: Vec::new(),
            defaults: Vec::new(),
            dyes: Vec::new(),
        }
    }

    /// Adds something to hold without files, with a material for each of its parts.
    pub fn add(&mut self, mut thing: Thing, own: Vec<Material>) {
        thing.materials = (self.materials.len()..self.materials.len() + own.len()).collect();
        self.materials.extend(own);
        self.things.push(thing);
    }

    /// Returns the materials of the parts of something to hold.
    pub fn coats<'a>(&'a self, thing: &'a Thing) -> impl Iterator<Item = &'a Material> {
        thing
            .materials
            .iter()
            .map(|number| &self.materials[*number])
    }

    /// Reads the characters on the map with this name, or returns nothing when it is not on this computer.
    ///
    /// Their textures have at most this many pixels on a side.
    /// Parts that are broken are left out, and named in [`Wardrobe::problems`].
    ///
    /// # Errors
    ///
    /// Fails when the body that everyone has can't be read.
    pub fn open(map: &str, most: u32) -> Result<Option<Wardrobe>, Error> {
        let folders = Folders::find(map);
        folders
            .map(|folders| Self::read(&folders, most))
            .transpose()
    }

    pub(crate) fn read(folders: &Folders, most: u32) -> Result<Wardrobe, Error> {
        let mut problems = Vec::new();
        let player = folders.open(PLAYER, "prefab")?.json()?;
        let player = Prefab::new(&player["RootObject"]);
        let face = player.first(FACE)?;
        let shown = player.component(&face["TargetRenderer"]);
        let shown = shown.ok_or(Error::Missing("body"))?;
        let (model, body) = open_model(folders, shown)?;
        let body = Item {
            slot: String::new(),
            name: String::new(),
            swings: check(&mut problems, "body", Swing::read_all(&player, &body.bones)),
            casts_shadow: casts_shadow(shown),
            cover: None,
            model: body,
        };
        let mut attachments = body.model.attachments.clone();
        attachments.extend(climbing(&player));
        let surface = folders.open(SURFACE, "surface");
        let surface = surface.and_then(|surface| Surface::read(&surface));
        let surface = check(&mut problems, SURFACE, surface);
        let ragdoll = physics::read(&model, &body.model.bones, surface, &mut problems);
        let ragdoll = check(&mut problems, "ragdoll", ragdoll);
        let animations = Animations::read(folders, GRAPH, &body.model.bones, &[], &mut problems);
        let animations = check(&mut problems, "animations", animations.map(Some));
        let physique = Physique::read(&player, surface);
        let physique = check(&mut problems, "physique", physique.map(Some));

        let layers = list(&face["Layers"]).iter();
        let defaults = layers.filter_map(|layer| path(&layer["FaceElement"]));
        let defaults = defaults.map(|name| (name, Element::read(folders, "", name)));
        let defaults = keep(&mut problems, defaults.collect());
        let elements = player.all(ELEMENTS).flat_map(|(_, component)| {
            let slot = component["LinkedValueId"].as_str().unwrap_or_default();
            let elements = list(&component["Elements"]).iter().filter_map(path);
            elements.map(move |name| (name, Element::read(folders, slot, name)))
        });
        let mut elements = keep(&mut problems, elements.collect());
        let faces = list(&face["PossibleOverrides"]).iter().filter_map(path);
        let faces = faces.map(|name| (name, Element::read_face(folders, name)));
        elements.extend(keep(&mut problems, faces.collect()).into_iter().flatten());
        let dyes = player.all(DYES).map(|(object, component)| {
            let name = object.value["Name"].as_str().unwrap_or_default();
            (name, Dye::read(&player, component))
        });
        let dyes = keep(&mut problems, dyes.collect());

        let face = pictures(&defaults.iter().collect::<Vec<_>>());
        if face.is_none() {
            problems.push(format!("face: {}", Error::Missing("picture")));
        }
        let mut names = Names::with_face(face);
        let items = Item::read_all(folders, &player, &mut problems);
        let items = [body].into_iter().chain(items);
        let pieces: Vec<Piece> = items
            .map(|item| item.piece(folders, &mut names, &mut problems))
            .collect();
        let mut things = gear::read_all(folders, &mut problems);
        things.extend(fish::read_all(folders, &mut problems));
        let things = things
            .into_iter()
            .map(|item| item.thing(folders, &mut names, &mut problems))
            .collect();
        let grip = Grip::read(folders, &pieces[0].bones, &attachments);
        let grip = check(&mut problems, "rods", grip.map(Some));
        let sprites = sprites::read_all(folders, &mut names, &mut problems);
        let mut number = |name: &String, content| Some(names.texture(name, content));
        let mut numbered = |elements: Vec<Element<String>>| -> Vec<Element> {
            let elements = elements.iter();
            elements.filter_map(|one| one.with(&mut number)).collect()
        };
        let (elements, defaults) = (numbered(elements), numbered(defaults));

        let (materials, wanted) = names.into_parts();
        let (textures, numbers) = textures::read_all(folders, &wanted, most, &mut problems);
        let mut find = |texture: &usize, _| numbers[*texture];
        let mut found = |elements: &[Element]| -> Vec<Element> {
            let elements = elements.iter();
            elements.filter_map(|one| one.with(&mut find)).collect()
        };
        let (elements, defaults) = (found(&elements), found(&defaults));
        let pieces = pieces.into_iter().map(|piece| Piece {
            cover: piece
                .cover
                .and_then(|(side, mask)| Some((side, numbers[mask]?))),
            ..piece
        });
        Ok(Wardrobe {
            pieces: pieces.collect(),
            attachments,
            ragdoll,
            physique,
            animations,
            things,
            grip,
            sprites: sprites.iter().map(|one| numbers[(*one)?]).collect(),
            textures,
            problems,
            materials: materials.iter().map(|one| one.with(&mut find)).collect(),
            elements,
            defaults,
            dyes,
            ..Wardrobe::new(Vec::new())
        })
    }
}

/// Is something to wear whose materials and textures only have names.
struct Item {
    slot: String,
    name: String,
    model: Rigged,
    swings: Vec<Swing>,
    casts_shadow: bool,
    cover: Option<(usize, String)>,
}

impl Item {
    /// Reads everything that a player can wear.
    fn read_all(folders: &Folders, player: &Prefab, problems: &mut Vec<String>) -> Vec<Self> {
        let mut wanted = Vec::new();
        for (_, component) in player.all(PIECES) {
            let slot = component["LinkedValueId"].as_str().unwrap_or_default();
            // Skin asks for the top before the bottom.
            let sides = ["UPPER", "LOWER"];
            let side = sides.iter().position(|side| component["Slot"] == *side);
            let name = path(&component["PossibleMeshes"]).unwrap_or_default();
            let items = folders.open(name, "list").and_then(|file| file.json());
            let items = check(problems, name, items);
            let items = list(&items["Prefabs"]).iter();
            let items = items.filter_map(|item| item["prefab"].as_str());
            wanted.extend(items.map(|item| (slot, side, item.to_owned())));
        }
        let items = wanted.par_iter().map(|(slot, side, name)| {
            let item = Item::read(folders, slot, *side, name);
            (name.as_str(), item)
        });
        keep(problems, items.collect())
    }

    fn read(folders: &Folders, slot: &str, side: Option<usize>, name: &str) -> Result<Self, Error> {
        let file = folders.open(name, "prefab")?.json()?;
        let root = &file["RootObject"];
        let prefab = Prefab::new(root);
        let shown = prefab.first(SHOWN)?;
        let (_, model) = open_model(folders, shown)?;
        let mut covers = prefab.all(COVER);
        let cover = covers.find_map(|(_, cover)| texture(&cover["TargetClippingMask"]));
        Ok(Item {
            slot: slot.to_owned(),
            name: root["Name"].as_str().unwrap_or_default().to_owned(),
            swings: Swing::read_all(&prefab, &model.bones)?,
            casts_shadow: casts_shadow(shown),
            cover: side.zip(cover.map(str::to_owned)),
            model,
        })
    }

    /// Gives numbers to the materials and textures.
    fn piece(self, folders: &Folders, names: &mut Names, problems: &mut Vec<String>) -> Piece {
        let mut materials = Vec::new();
        let meshes = self.model.meshes.into_iter().map(|(binds, parts)| {
            let parts = parts.into_iter().filter_map(|mut part| {
                let (material, paint) = names.material(folders, &part.material, problems)?;
                paint.dress(&mut part.mesh);
                materials.push(*material);
                Some(part.mesh)
            });
            let parts = parts.collect();
            Skinned { binds, parts }
        });
        Piece {
            slot: self.slot,
            name: self.name,
            bones: self.model.bones,
            meshes: meshes.collect(),
            swings: self.swings,
            casts_shadow: self.casts_shadow,
            materials,
            cover: self
                .cover
                .map(|(side, mask)| (side, names.texture(&mask, Content::Numbers))),
        }
    }
}

/// Opens the model that a component shows.
fn open_model(folders: &Folders, shown: &Value) -> Result<(Resource, Rigged), Error> {
    let file = folders.open(path(&shown["Model"]).unwrap_or_default(), "model")?;
    let model = bones::read(folders, &file)?;
    Ok((file, model))
}

/// Returns the place on a player that stays on a wall while it climbs.
fn climbing(player: &Prefab) -> Option<Bone> {
    let origin = player.object(&player.first(CLIMBING).ok()?["ClimbOrigin"])?;
    let (_, turn, place) = origin.place.to_scale_rotation_translation();
    Some(Bone {
        name: origin.value["Name"].as_str()?.to_owned(),
        parent: None,
        place,
        turn,
    })
}

/// Returns what was read, or nothing much and a note of why it could not be.
fn check<T: Default>(problems: &mut Vec<String>, name: &str, read: Result<T, Error>) -> T {
    read.unwrap_or_else(|e| {
        problems.push(format!("{name}: {e}"));
        T::default()
    })
}

/// Returns everything that could be read, and notes why the rest could not be.
fn keep<T>(problems: &mut Vec<String>, read: Vec<(&str, Result<T, Error>)>) -> Vec<T> {
    let kept = read.into_iter().filter_map(|(name, read)| {
        let read = read.map_err(|e| problems.push(format!("{name}: {e}")));
        read.ok()
    });
    kept.collect()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::{env, fs, process};

    use serde_json::json;

    use super::*;
    use crate::animation;
    use crate::kv3::tests::write;
    use crate::material::Kind;
    use crate::model::bones::tests::compile as model;
    use crate::model::physics::tests::compile as ragdoll;
    use crate::resource::tests::{Packing, file};
    use crate::texture::tests::write as picture;

    /// Is a folder with a small wardrobe, which is gone after the test.
    struct Closet(PathBuf);

    impl Drop for Closet {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    impl Closet {
        fn new(name: &str) -> Self {
            let folder = env::temp_dir().join(format!("lycan_map-closet-{name}-{}", process::id()));
            fs::create_dir_all(folder.join("prefabs")).unwrap();
            fs::create_dir_all(folder.join("surfaces")).unwrap();
            fs::create_dir_all(folder.join("models/player")).unwrap();
            let closet = Closet(folder);
            closet.text(PLAYER, &player());
            for (name, bytes) in animation::tests::files() {
                closet.write(name, &bytes);
            }
            closet.text(SURFACE, &json!({ "Friction": 0.5 }));
            closet.write("skin.vmat", &material("toon_lit_mouse", "g_tGradientMask"));
            closet.write("face.vmat", &material("toon_face", "g_tSpecularMask"));
            closet.write("hair.vmat", &material("lit_clamped", "g_tMainTex"));
            for name in ["a.vtex", "sheet.vtex", "eye mask.vtex", "mask.vtex"] {
                closet.write(name, &picture(4, 1, Packing::Plain));
            }
            let body = |materials: &[&str], others: &[(&str, &[u8])]| {
                model([-1, 0], ["arm", "root"], Packing::Packed, materials, others)
            };
            let fall = ragdoll(|_| ());
            closet.write(
                "body.vmdl",
                &body(&["skin.vmat", "face.vmat"], &[("PHYS", &fall)]),
            );
            closet.write("hair.vmdl", &body(&["hair.vmat"], &[]));
            for (name, shadow, mask) in [("bob", "On", None), ("coat", "Off", Some("mask.vtex"))] {
                let prefab = json!({ "RootObject": { "Name": name, "Components": [
                    { "__type": SHOWN, "Model": "hair.vmdl", "RenderType": shadow },
                    { "__type": COVER, "TargetClippingMask": { "compiled": mask } },
                ] } });
                closet.text(&format!("{name}.prefab"), &prefab);
                let list = json!({ "Prefabs": [{ "prefab": format!("{name}.prefab") }] });
                closet.text(&format!("{name}.pfl"), &list);
            }
            let rod = model(
                [-1, 0],
                ["hand_R", "root"],
                Packing::Packed,
                &["hair.vmat"],
                &[],
            );
            closet.write("rod.vmdl", &rod);
            fs::create_dir_all(closet.0.join("data/upgrades")).unwrap();
            for (name, category) in [("rod1", "ROD"), ("line1", "LINE")] {
                let upgrade = json!({
                    "category": category, "nameId": "upgrades.rod_1", "DisplayModelVmdl": "rod.vmdl",
                });
                closet.text(&format!("data/upgrades/{name}.upg"), &upgrade);
            }
            let sheet = json!({
                "SpriteSheet": { "compiled": "sheet.vtex" }, "SpriteSheetMask": "eye mask.vtex",
                "TileCountX": 2, "TileCountY": 4,
            });
            closet.text("sheet.sht", &sheet);
            for (layer, tile) in [
                ("Eye", 0),
                ("Iris", 1),
                ("Mouth", 2),
                ("Eyebrow", 3),
                ("Extra", 4),
                ("Eye", 7),
            ] {
                let animation = json!({
                    "Id": "IDLE", "Frames": [{ "SpriteSheet": "sheet.sht", "TileIndex": tile }],
                    "UseEyeMask": layer == "Eye",
                });
                let face = json!({ "Layer": layer, "FaceAnimations": [animation] });
                closet.text(&format!("{layer}_{tile}.fac"), &face);
            }
            let smug = json!({ "Elements": [{ "Path": "Eye_7.fac" }] });
            closet.text("smug.fo", &smug);
            closet
        }

        fn write(&self, name: &str, bytes: &[u8]) {
            let name = name.to_lowercase();
            fs::write(self.0.join(format!("{name}_c")), bytes).unwrap();
        }

        fn text(&self, name: &str, text: &Value) {
            self.write(name, &file(&[("DATA", text.to_string().as_bytes())], b""));
        }

        fn open(&self) -> Wardrobe {
            Wardrobe::read(&Folders::only(self.0.clone()), 1024).unwrap()
        }
    }

    /// Writes a gray material with one texture.
    fn material(shader: &str, texture: &str) -> Vec<u8> {
        let settings = json!({
            "m_shaderName": format!("shaders/{shader}.shader"),
            "m_textureParams": [{ "m_name": texture, "m_pValue": "a.vtex" }],
            "m_vectorParams": [{ "m_name": "BaseColor", "m_value": [0.5, 0.5, 0.5, 1.0] }],
        });
        file(&[("DATA", &write(&settings, Packing::Packed))], b"")
    }

    /// Writes a player who can wear hair and a coat, and is no body that moves.
    fn player() -> Value {
        let dye = |slot: &str, targets: &[&str]| {
            let targets = targets.iter().map(|target| json!({ "PropertyId": target }));
            json!({ "Name": slot, "Components": [{
                "__type": DYES, "LinkedValueId": slot, "ColorTargets": targets.collect::<Vec<_>>(),
                "PossibleColors": ["0.25,0.5,1,1", "0,0,0,1"], "DefaultValueIndex": 0,
                "ConvertColorToLinear": slot == "hair_color",
                "TargetLogicMesh": (slot == "hair_color").then(|| {
                    json!({ "component_id": "hair logic", "go": "hair" })
                }),
            }] })
        };
        let layers = ["Eye_0", "Iris_1", "Mouth_2", "Eyebrow_3", "Extra_4"];
        let layers = layers.map(|name| json!({ "FaceElement": { "Path": format!("{name}.fac") } }));
        let clothes = |slot: &str, side: &str, list: &str| {
            json!({ "__guid": slot, "Components": [{
                "__type": PIECES, "__guid": format!("{slot} logic"), "LinkedValueId": slot,
                "Slot": side, "PossibleMeshes": { "Path": list },
            }] })
        };
        json!({ "RootObject": { "Name": "player", "Components": [
            { "__type": CLIMBING, "ClimbOrigin": { "go": "origin" } },
            { "__type": FACE, "Layers": layers, "PossibleOverrides": [{ "Path": "smug.fo" }], "TargetRenderer": { "go": "body", "component_id": "shown" } },
        ], "Children": [
            { "__guid": "body", "Position": "0,0,2", "Components": [
                { "__type": SHOWN, "__guid": "shown", "Model": { "Path": "body.vmdl" } },
            ], "Children": [{ "__guid": "origin", "Name": "origin", "Position": "1,0,3" }] },
            clothes("hair", "GENERIC", "bob.pfl"),
            clothes("bot", "LOWER", "coat.pfl"),
            { "Enabled": false, "Children": [clothes("hat", "GENERIC", "hat.pfl")] },
            { "Components": [{ "__type": ELEMENTS, "LinkedValueId": "eye", "Elements": [
                { "Path": "Eye_0.fac" }, { "Path": "Eye_7.fac" },
            ] }] },
            dye("hair_color", &["EyebrowTint"]),
            dye("eye_color", &["IrisTint"]),
            dye("ear_color_min", &["EarColorMin", "Unknown"]),
        ] } })
    }

    #[test]
    fn everyone_shares_the_same_pieces() {
        let wardrobe = Closet::new("shared").open();
        // This player has nothing else that moves it.
        let problems = [
            "physique: there is no Sandbox.PlayerController",
            "prefabs/gameplay/entities/dandelion.prefab: there is no prefab",
            "prefabs/items/firework_launcher.prefab: there is no prefab",
            "rods: there is no prefab",
            "fx/shiny_sparks.prefab, shiny_sparks: there is no prefab",
            "fx/splash_mouse.prefab, Ripple: there is no prefab",
            "fx/splash_mouse.prefab, Splash: there is no prefab",
            "fx/splash_mouse.prefab, Bubbles: there is no prefab",
            "fx/shake_burst.prefab, shake_burst: there is no prefab",
            "prefabs/gameplay/entities/dandelion.prefab, FluffFx: there is no prefab",
            "prefabs/gameplay/entities/dandelionspawn.prefab, SpeedLines: there is no prefab",
            "prefabs/items/firework_launched.prefab, Spray: there is no prefab",
            "prefabs/items/firework_launcher.prefab, Sparks: there is no prefab",
            "prefabs/vfx/level_up_fx.prefab, RankUpText: there is no prefab",
            "textures/dev/blue_noise_256.vtex: there is no texture",
        ];
        assert_eq!(wardrobe.problems, problems);
        let [rod] = &wardrobe.things[..] else {
            panic!("{:?} is not one rod", wardrobe.things);
        };
        assert_eq!(rod.name, "upgrades.rod_1");
        assert_eq!((rod.parts.len(), wardrobe.coats(rod).count()), (1, 1));
        let pieces = wardrobe.pieces.iter();
        let pieces =
            pieces.map(|piece| (piece.slot.as_str(), piece.name.as_str(), piece.casts_shadow));
        let expected = [
            ("", "", true),
            ("hair", "bob", true),
            ("bot", "coat", false),
        ];
        assert!(pieces.eq(expected));
        let body = &wardrobe.pieces[0];
        assert_eq!((body.bones.len(), body.meshes[0].binds.len()), (2, 2));
        assert_eq!((body.meshes[0].parts.len(), body.materials.len()), (2, 2));
        let limb = &wardrobe.ragdoll.limbs[0].body.colliders[0];
        assert_eq!(
            (wardrobe.ragdoll.joints.len(), limb.surface.friction),
            (1, 0.5)
        );
        let [hold, origin] = &wardrobe.attachments[..] else {
            panic!("{:?} are not two", wardrobe.attachments);
        };
        assert_eq!((hold.name.as_str(), hold.parent), ("hold", Some(1)));
        let place = glam::Vec3::new(1.0, 0.0, 5.0);
        assert_eq!((origin.parent, origin.place), (None, place));
    }

    #[test]
    fn an_outfit_has_its_pieces_colors_and_face() {
        let wardrobe = Closet::new("outfit").open();
        let outfit = wardrobe.dress(
            "hair=bob bot=coat hair_color=#ff8000 eye=Eye_7 eye_color=#00ff00",
            "",
        );
        assert!(outfit.problems.is_empty(), "{:?}", outfit.problems);
        let pieces: Vec<_> = outfit.worn.iter().map(|worn| worn.piece).collect();
        assert_eq!(pieces, [0, 1, 2]);
        let [skin, face] = &outfit.worn[0].materials[..] else {
            panic!("the body has no two materials");
        };
        let (Kind::Skin(skin), Kind::Face(face)) = (&skin.kind, &face.kind) else {
            panic!("{skin:?} and {face:?} are no skin and no face");
        };
        let (side, mask) = wardrobe.pieces[2].cover.unwrap();
        assert_eq!((side, skin.covers), (1, [None, Some(mask)]));
        // These two colors stay as they are, and the default is the first one.
        assert_eq!(
            (skin.ears[0], face.iris_color),
            ([0.25, 0.5, 1.0], [0.0, 1.0, 0.0])
        );
        let hair = outfit.worn[1].materials[0].color;
        let linear = [1.0, (128.0_f32 / 255.0).powf(2.2), 0.0];
        assert_eq!(face.eyebrow_color, linear);
        assert_eq!(hair, [0.5, 0.5 * linear[1], 0.0, 1.0]);
        // Only hair has the color of hair.
        assert_eq!(outfit.worn[2].materials[0].color, [0.5, 0.5, 0.5, 1.0]);
        let corners = [
            face.pictures.eyes,
            face.pictures.eye_mask,
            face.pictures.mouth,
        ];
        assert_eq!(
            corners.map(|tile| tile.corner),
            [[0.5, 0.75], [0.5, 0.75], [0.0, 0.25]]
        );
        assert_eq!(face.pictures.eyes.size, [0.5, 0.25]);
    }

    #[test]
    fn a_face_only_replaces_what_it_has() {
        let wardrobe = Closet::new("face").open();
        let face = |outfit, face| {
            let outfit = wardrobe.dress(outfit, face);
            let Kind::Face(face) = &outfit.worn[0].materials[1].kind else {
                panic!("{outfit:?} has no face");
            };
            face.pictures
        };
        let (own, other) = (face("", ""), face("eye=Eye_7", ""));
        assert_ne!(own, other);
        // It counts more than the eyes of the outfit, and leaves the mouth as it is.
        for outfit in ["", "eye=Eye_0"] {
            assert_eq!(face(outfit, "smug"), other);
        }
        assert_eq!(face("", "unknown"), own);
    }

    #[test]
    fn unknown_parts_of_an_outfit_are_left_out() {
        let wardrobe = Closet::new("unknown").open();
        let outfit = wardrobe.dress(
            "hair=long hat=bob shoes eye_color=#12 hair_color=#gggggg =",
            "",
        );
        assert_eq!(outfit.worn, wardrobe.dress("", "").worn);
        assert_eq!(outfit.worn.len(), 1);
        let parts = [
            "hair=long",
            "hat=bob",
            "shoes",
            "eye_color=#12",
            "hair_color=#gggggg",
            "=",
        ];
        let problems = parts.map(|part| format!("{part}: there is no such item"));
        assert_eq!(outfit.problems, problems);
    }

    #[test]
    fn broken_files_are_left_out_and_named() {
        let closet = Closet::new("broken");
        for name in ["hair.vmdl", "sheet.vtex", "eye_7.fac", "wave.anim"] {
            closet.write(name, b"broken");
        }
        closet.text(SURFACE, &json!({}));
        fs::remove_file(closet.0.join("mask.vtex_c")).unwrap();
        let wardrobe = closet.open();
        assert_eq!(wardrobe.pieces.len(), 1);
        for name in [
            "bob.prefab",
            "coat.prefab",
            "sheet.vtex",
            "Eye_7.fac",
            "wave.anim",
        ] {
            let is_named = |problem: &String| problem.starts_with(&format!("{name}: "));
            assert!(
                wardrobe.problems.iter().any(is_named),
                "{:?}",
                wardrobe.problems
            );
        }
        // Its face can't be seen, but the rest of its body can.
        let body = &wardrobe.dress("", "").worn[0].materials;
        assert_eq!([body[0].color[3], body[1].color[3]], [1.0, 0.0]);
        closet.write("body.vmdl", b"broken");
        let folders = Folders::only(closet.0.clone());
        assert!(Wardrobe::read(&folders, 1024).is_err());
    }

    #[test]
    #[ignore = "needs the files of the game"]
    fn everything_of_the_game_can_be_worn() {
        let wardrobe = Wardrobe::open("puddle_pond", 1024).unwrap().unwrap();
        assert!(wardrobe.problems.is_empty(), "{:?}", wardrobe.problems);
        assert!(wardrobe.physique.is_some());
        assert!(wardrobe.animations.is_some());
        assert!(wardrobe.grip.is_some());
        let mut things = wardrobe.things.iter();
        assert!(things.all(|thing| !thing.parts.is_empty()));
        let names: Vec<_> = wardrobe.things.iter().map(|thing| &*thing.name).collect();
        let fish = wardrobe.things.iter().filter(|thing| thing.catch.is_some());
        assert_eq!(fish.count(), 67);
        assert!(wardrobe.sprites.iter().all(Option::is_some));
        for kind in 1..=5 {
            for name in ["rod", "bobber"] {
                let name = format!("upgrades.{name}_{kind}");
                assert!(names.contains(&&*name), "{names:?}");
            }
        }
        let ragdoll = &wardrobe.ragdoll;
        assert_eq!((ragdoll.limbs.len(), ragdoll.joints.len()), (14, 13));
        let items = wardrobe
            .pieces
            .iter()
            .skip(1)
            .map(|piece| (&piece.slot, &piece.name));
        let faces = wardrobe.elements.iter().map(|element| element.names());
        let (emotes, faces): (Vec<_>, Vec<_>) = faces.partition(|(slot, _)| *slot == "emotes");
        // A smile is also the first mouth of the game.
        let outfit = "mouth=mouth_5";
        let own = wardrobe.dress(outfit, "").worn;
        assert!(emotes.len() > 10, "{emotes:?}");
        for (_, name) in emotes {
            assert_ne!(wardrobe.dress(outfit, name).worn, own, "{name}");
        }
        for (slot, name) in items.chain(faces) {
            let outfit = wardrobe.dress(&format!("{slot}={name}"), "");
            assert!(outfit.problems.is_empty(), "{:?}", outfit.problems);
            assert!(!outfit.worn.last().unwrap().materials.is_empty(), "{name}");
        }
    }
}
