//! Dresses characters in the outfits that recordings have.

use serde_json::Value;

use super::Wardrobe;
use super::prefab::Prefab;
use crate::error::Error;
use crate::folders::Folders;
use crate::json::{list, numbers, path, texture};
use crate::material::{Kind, Material, Pictures, Tile};
use crate::texture::Content;

/// Is the power that turns the colors of outfits into linear ones.
const GAMMA: f32 = 2.2;
/// Is how many pictures the game expects in both directions of a sheet that does not say it.
const TILES: u64 = 5;

/// Is what a character has on.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outfit {
    /// Are all pieces that it has on, starting with its body.
    pub worn: Vec<Worn>,
    /// Says what is left out because the wardrobe does not have it.
    pub problems: Vec<String>,
}

/// Is a piece in the colors of an outfit.
#[derive(Clone, Debug, PartialEq)]
pub struct Worn {
    /// Is the number of the piece.
    pub piece: usize,
    /// Are the materials of all parts of its meshes, in the same order.
    pub materials: Vec<Material>,
}

/// Is a picture that an outfit can have as a part of its face.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Element<T = usize> {
    /// Is the part of the outfit that names it.
    slot: String,
    name: String,
    /// Is what the game calls the part of the face.
    layer: String,
    picture: Tile<T>,
    /// Says where irises are hidden, which only eyes do.
    mask: Option<Tile<T>>,
}

/// Is the part of an outfit that has faces of emotes, which no recording names.
const EMOTES: &str = "emotes";

/// Is a color that an outfit can have.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Dye {
    /// Is the part of the outfit that has it.
    slot: String,
    /// Is the color of everyone who has none.
    default: [f32; 3],
    is_linear: bool,
    /// Are the names of what it colors on the body.
    targets: Vec<String>,
    /// Is the part of the outfit whose pieces have this color too.
    pieces: Option<String>,
}

impl Element<String> {
    /// Reads a picture that rests, because only faces that talk or blink have more.
    pub(super) fn read(folders: &Folders, slot: &str, name: &str) -> Result<Self, Error> {
        let file = folders.open(name, "face")?.json()?;
        let mut animations = list(&file["FaceAnimations"]).iter();
        let rest = animations.find(|animation| animation["Id"] == "IDLE");
        let rest = rest.ok_or(Error::Missing("face at rest"))?;
        let frame = &rest["Frames"][0];
        let sheet = path(&frame["SpriteSheet"]).ok_or(Error::Missing("sheet"))?;
        let sheet = folders.open(sheet, "sheet")?.json()?;
        let count = |name: &str| sheet[name].as_u64().unwrap_or(TILES);
        let [columns, rows] = ["TileCountX", "TileCountY"].map(count);
        let tile = frame["TileIndex"].as_u64().unwrap_or(0);
        if columns == 0 || tile / columns >= rows {
            return Err(Error::Missing("tile"));
        }
        let size = [1.0 / columns as f32, 1.0 / rows as f32];
        let corner = [tile % columns, tile / columns].map(|tile| tile as f32);
        let picture = |name: &str| {
            let sheet = texture(&sheet[name]).ok_or(Error::Missing("picture"))?;
            Ok::<_, Error>(Tile {
                sheet: sheet.to_owned(),
                corner: [corner[0] * size[0], corner[1] * size[1]],
                size,
            })
        };
        let has_mask = rest["UseEyeMask"] == true;
        let file_name = name.rsplit('/').next().unwrap_or(name);
        Ok(Element {
            slot: slot.to_owned(),
            name: file_name.trim_end_matches(".fac").to_owned(),
            layer: file["Layer"].as_str().unwrap_or_default().to_owned(),
            picture: picture("SpriteSheet")?,
            mask: has_mask.then(|| picture("SpriteSheetMask")).transpose()?,
        })
    }
}

impl Element<String> {
    /// Reads the pictures that a face puts in place of others while someone makes it.
    pub(super) fn read_face(folders: &Folders, name: &str) -> Result<Vec<Self>, Error> {
        let file = folders.open(name, "face")?.json()?;
        let pictures = list(&file["Elements"]).iter().filter_map(path);
        let pictures = pictures.map(|picture| Element::read(folders, EMOTES, picture));
        let mut pictures = pictures.collect::<Result<Vec<_>, _>>()?;
        let file_name = name.rsplit('/').next().unwrap_or(name);
        for picture in &mut pictures {
            file_name
                .trim_end_matches(".fo")
                .clone_into(&mut picture.name);
        }
        Ok(pictures)
    }
}

impl<T> Element<T> {
    /// Returns whether it belongs to the face with this name that someone can make.
    fn is_of(&self, face: &str) -> bool {
        self.slot == EMOTES && self.name == face
    }

    /// Returns the part of an outfit that it is for, and its name there.
    #[cfg(test)]
    pub(super) fn names(&self) -> (&String, &String) {
        (&self.slot, &self.name)
    }

    /// Replaces all textures, or returns nothing if one has no replacement.
    pub(super) fn with<U>(
        &self,
        find: &mut impl FnMut(&T, Content) -> Option<U>,
    ) -> Option<Element<U>> {
        Some(Element {
            slot: self.slot.clone(),
            name: self.name.clone(),
            layer: self.layer.clone(),
            picture: self.picture.with(Content::Colors, find)?,
            mask: match &self.mask {
                Some(mask) => Some(mask.with(Content::Numbers, find)?),
                None => None,
            },
        })
    }
}

/// Returns the pictures of a face, for which the first element of each layer counts.
pub(super) fn pictures<T: Clone>(elements: &[&Element<T>]) -> Option<Pictures<T>> {
    let find = |layer| elements.iter().find(|element| element.layer == layer);
    let picture = |layer| Some(find(layer)?.picture.clone());
    Some(Pictures {
        eyes: picture("Eye")?,
        eye_mask: find("Eye")?.mask.clone()?,
        irises: picture("Iris")?,
        extra: picture("Extra")?,
        mouth: picture("Mouth")?,
        eyebrows: picture("Eyebrow")?,
    })
}

/// Returns the pictures of a face that has only one, which is where the eyes of others are.
pub(super) fn alone<T: Clone>(element: &Element<T>) -> Pictures<T> {
    // Nothing is in the corner of any sheet.
    let nothing = Tile {
        corner: [0.0; 2],
        size: [0.0; 2],
        ..element.picture.clone()
    };
    Pictures {
        eyes: element.picture.clone(),
        eye_mask: nothing.clone(),
        irises: nothing.clone(),
        extra: nothing.clone(),
        mouth: nothing.clone(),
        eyebrows: nothing,
    }
}

impl Dye {
    /// Reads a color from a component of the player.
    pub(super) fn read(prefab: &Prefab, component: &Value) -> Result<Self, Error> {
        let slot = component["LinkedValueId"].as_str();
        let first = component["DefaultValueIndex"].as_u64().unwrap_or(0) as usize;
        let default = numbers(&component["PossibleColors"][first]);
        let [red, green, blue, _] = default.ok_or(Error::Missing("color"))?;
        let targets = list(&component["ColorTargets"]).iter();
        let targets = targets.filter_map(|target| target["PropertyId"].as_str());
        let pieces = prefab.component(&component["TargetLogicMesh"]);
        let pieces = pieces.and_then(|pieces| pieces["LinkedValueId"].as_str());
        Ok(Dye {
            slot: slot.ok_or(Error::Missing("name"))?.to_owned(),
            default: [red, green, blue],
            is_linear: component["ConvertColorToLinear"] == true,
            targets: targets.map(str::to_owned).collect(),
            pieces: pieces.map(str::to_owned),
        })
    }

    /// Colors a material of a piece from this part of the outfit.
    fn color(&self, color: [f32; 3], slot: &str, material: &mut Material) {
        let color = match self.is_linear {
            true => color.map(|part| part.powf(GAMMA)),
            false => color,
        };
        if self.pieces.as_deref() == Some(slot) {
            for (part, color) in material.color.iter_mut().zip(color) {
                *part *= color;
            }
        }
        for target in &self.targets {
            match (target.as_str(), &mut material.kind) {
                ("BodyColorMin", Kind::Skin(skin)) => skin.skin[0] = color,
                ("BodyColorMax", Kind::Skin(skin)) => skin.skin[1] = color,
                ("EarColorMin", Kind::Skin(skin)) => skin.ears[0] = color,
                ("EarColorMax", Kind::Skin(skin)) => skin.ears[1] = color,
                ("IrisTint", Kind::Face(face)) => face.iris_color = color,
                ("EyebrowTint", Kind::Face(face)) => face.eyebrow_color = color,
                ("ExtraTint", Kind::Face(face)) => face.extra_color = color,
                _ => {}
            }
        }
    }
}

impl Wardrobe {
    /// Returns what a character looks like in an outfit, as recordings describe it.
    ///
    /// That is a text such as `hair=hair_2 hair_color=#4f3621`.
    /// Clothes that it does not name are not worn, but everyone has the first face and colors of the game without others.
    /// `face` is the name of one that they make for a while, such as `smug`, and changes nothing if it is unknown.
    #[must_use]
    pub fn dress(&self, outfit: &str, face: &str) -> Outfit {
        let mut problems = Vec::new();
        let mut pieces = vec![0];
        let made = self.elements.iter().filter(|element| element.is_of(face));
        let mut elements: Vec<_> = made.collect();
        let mut colors: Vec<_> = self.dyes.iter().map(|dye| dye.default).collect();
        for part in outfit.split_whitespace() {
            let (slot, item) = part.split_once('=').unwrap_or_default();
            let is_it = |piece: &super::Piece| piece.slot == slot && piece.name == item;
            let piece = self.pieces.iter().position(is_it);
            // Everyone already has the body, which has no name.
            let piece = piece.filter(|piece| *piece > 0);
            let mut known = self.elements.iter();
            let element = known.find(|element| element.slot == slot && element.name == item);
            let dye = self.dyes.iter().position(|dye| dye.slot == slot);
            match (piece, element, dye.zip(color(item))) {
                (Some(piece), ..) => pieces.push(piece),
                (_, Some(element), _) => elements.push(element),
                (_, _, Some((dye, color))) => colors[dye] = color,
                _ => problems.push(format!("{part}: {}", Error::Missing("such item"))),
            }
        }
        let mut covers = [None; 2];
        for (side, mask) in pieces.iter().filter_map(|piece| self.pieces[*piece].cover) {
            covers[side] = Some(mask);
        }
        elements.extend(&self.defaults);
        let face = pictures(&elements);
        let worn = pieces.into_iter().map(|number| {
            let piece = &self.pieces[number];
            let materials = piece.materials.iter().map(|material| {
                let mut material = self.materials[*material].clone();
                match (&mut material.kind, face) {
                    (Kind::Skin(skin), _) => skin.covers = covers,
                    (Kind::Face(old), Some(new)) => old.pictures = new,
                    _ => {}
                }
                for (dye, color) in self.dyes.iter().zip(&colors) {
                    dye.color(*color, &piece.slot, &mut material);
                }
                material
            });
            Worn {
                piece: number,
                materials: materials.collect(),
            }
        });
        Outfit {
            worn: worn.collect(),
            problems,
        }
    }
}

/// Reads a color such as `#4f3621`.
fn color(text: &str) -> Option<[f32; 3]> {
    let digits = text.strip_prefix('#').filter(|digits| digits.len() == 6)?;
    let [_, parts @ ..] = u32::from_str_radix(digits, 16).ok()?.to_be_bytes();
    Some(parts.map(|part| f32::from(part) / 255.0))
}
