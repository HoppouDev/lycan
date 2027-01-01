//! Reads animals and shopkeepers, which are made of the same parts as people, only fewer.

use serde_json::Value;

use super::outfit::{Element, alone};
use super::prefab::Prefab;
use super::swing::Swing;
use super::{Item, SHOWN, Wardrobe, check, open_model};
use crate::animation::Animations;
use crate::error::Error;
use crate::folders::Folders;
use crate::json::{casts_shadow, list, path};
use crate::names::Names;
use crate::texture as textures;

/// Says what somebody on a map is.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum Species {
    /// Is a player.
    #[default]
    Mouse,
    /// Sells clothes.
    Hamster,
    /// Sells everything for fishing.
    Rat,
    /// Buys fish.
    Cat,
    /// Swims and walks.
    Duck,
    /// Flies from flower to flower.
    Bee,
    /// Crawls, and hides from people.
    Snail,
}

/// Says where the files of an animal are.
struct Files {
    /// Is the prefab that has it, unless the scene of the map does.
    prefab: Option<&'static str>,
    model: &'static str,
    graph: &'static str,
    /// Is the only picture in its face, if it has one.
    face: Option<&'static str>,
}

impl Species {
    /// Are all that are no people.
    pub const ANIMALS: [Species; 6] = [
        Species::Hamster,
        Species::Rat,
        Species::Cat,
        Species::Duck,
        Species::Bee,
        Species::Snail,
    ];

    /// Returns who stands on a map with this model.
    pub(crate) fn of_keeper(model: &str) -> Option<Self> {
        let keepers = [Species::Hamster, Species::Rat, Species::Cat];
        let is_it = |keeper: &Species| keeper.files().is_some_and(|files| files.model == model);
        keepers.into_iter().find(is_it)
    }

    /// Returns where its files are, which are others for players.
    const fn files(self) -> Option<Files> {
        Some(match self {
            Species::Mouse => return None,
            Species::Hamster => Files {
                prefab: None,
                model: "models/hamster.vmdl",
                graph: "animgraphs/hamster.ag",
                face: Some("data/customization/face/npcs/ham_1.fac"),
            },
            Species::Rat => Files {
                prefab: None,
                model: "models/rat.vmdl",
                graph: "animgraphs/rat.ag",
                face: Some("data/customization/face/npcs/rat_1.fac"),
            },
            Species::Cat => Files {
                prefab: None,
                model: "source/cat/cat.vmdl",
                graph: "animgraphs/cat.ag",
                face: None,
            },
            Species::Duck => Files {
                prefab: Some("prefabs/gameplay/entities/animals/duck.prefab"),
                model: "models/animals/duck.vmdl",
                graph: "animgraphs/duck.ag",
                face: None,
            },
            Species::Bee => Files {
                prefab: Some("prefabs/gameplay/entities/animals/bee.prefab"),
                model: "models/animals/bee.vmdl",
                graph: "animgraphs/bee.ag",
                face: None,
            },
            Species::Snail => Files {
                prefab: Some("prefabs/gameplay/entities/animals/snail.prefab"),
                model: "models/animals/snail.vmdl",
                graph: "animation/snail/snail.ag",
                face: None,
            },
        })
    }
}

impl Wardrobe {
    /// Reads an animal of the map with this name, or returns nothing when it is not on this computer.
    ///
    /// Everything is as for [`Wardrobe::open`], which is for players.
    ///
    /// # Errors
    ///
    /// Fails when its body can't be read.
    pub fn open_animal(map: &str, most: u32, species: Species) -> Result<Option<Wardrobe>, Error> {
        let folders = Folders::find(map);
        folders
            .map(|folders| Wardrobe::read_species(&folders, map, most, species))
            .transpose()
    }

    pub(crate) fn read_species(
        folders: &Folders,
        map: &str,
        most: u32,
        species: Species,
    ) -> Result<Wardrobe, Error> {
        let Some(files) = species.files() else {
            return Wardrobe::read(folders, most);
        };
        Ok(Wardrobe {
            species,
            ..read(folders, map, most, &files)?
        })
    }
}

fn read(folders: &Folders, map: &str, most: u32, files: &Files) -> Result<Wardrobe, Error> {
    let mut problems = Vec::new();
    let scene = format!("scenes/{map}.scene");
    let file = folders.open(files.prefab.unwrap_or(&scene), "scene")?;
    let file = file.json()?;
    let root = match files.prefab {
        Some(_) => Some(&file["RootObject"]),
        // Its place on the map is that of a `Keeper`.
        None => seek(list(&file["GameObjects"]), files.model),
    };
    let prefab = Prefab::new(root.ok_or(Error::Missing("animal"))?);
    let shown = prefab
        .all(SHOWN)
        .find(|(_, shown)| is_of(shown, files.model));
    let (object, shown) = shown.ok_or(Error::Missing("body"))?;
    let (_, mut body) = open_model(folders, shown)?;
    let attachments = body.attachments.clone();
    let morphs = body.morphs.clone();
    let animations = Animations::read(folders, files.graph, &body.bones, &morphs, &mut problems);
    let animations = check(&mut problems, "animations", animations.map(Some));
    let face = files.face.map(|name| {
        let face = Element::read(folders, "", name);
        check(&mut problems, name, face.map(|face| Some(alone(&face))))
    });
    let swings = Swing::read_all(&prefab, &body.bones);
    let swings = check(&mut problems, "swinging bones", swings);
    let choices = body.take_choices();
    let item = |slot, name, model, swings| Item {
        slot,
        name,
        model,
        swings,
        casts_shadow: casts_shadow(shown),
        cover: None,
    };
    let body = item(String::new(), String::new(), body, swings);
    let choices = choices.into_iter();
    let choices = choices.map(|((slot, name), model)| item(slot, name, model, Vec::new()));
    let mut names = Names::with_face(face.flatten());
    let pieces = [body].into_iter().chain(choices);
    let pieces = pieces.map(|item| item.piece(folders, &mut names, &mut problems));
    let pieces = pieces.collect();
    let (materials, wanted) = names.into_parts();
    let (textures, numbers) = textures::read_all(folders, &wanted, most, &mut problems);
    let mut find = |texture: &usize, _| numbers[*texture];
    Ok(Wardrobe {
        place: object.place,
        attachments,
        morphs,
        animations,
        pieces,
        materials: materials.iter().map(|one| one.with(&mut find)).collect(),
        textures,
        problems,
        ..Wardrobe::new(Vec::new())
    })
}

/// Returns whether a component shows this model.
fn is_of(shown: &Value, model: &str) -> bool {
    path(&shown["Model"]) == Some(model)
}

/// Returns the first object that is on and shows this model.
fn seek<'a>(objects: &'a [Value], model: &str) -> Option<&'a Value> {
    let mut objects = objects.iter().filter(|object| object["Enabled"] != false);
    objects.find_map(|object| {
        let mut shown = list(&object["Components"]).iter();
        let has_it = shown
            .any(|one| one["__type"] == SHOWN && one["__enabled"] != false && is_of(one, model));
        match has_it {
            true => Some(object),
            false => seek(list(&object["Children"]), model),
        }
    })
}

#[cfg(test)]
mod tests {
    use glam::Vec3;

    use super::*;
    use crate::map::Map;
    use crate::material::Kind;

    #[test]
    #[ignore = "needs the files of the game"]
    fn all_animals_of_the_game_have_bodies() {
        for species in Species::ANIMALS {
            let wardrobe = Wardrobe::open_animal("puddle_pond", 1024, species);
            let wardrobe = wardrobe.unwrap().unwrap();
            assert_eq!(wardrobe.species, species);
            assert!(wardrobe.problems.is_empty(), "{:?}", wardrobe.problems);
            assert!(wardrobe.animations.is_some());
            let body = &wardrobe.dress("", "").worn[..];
            assert_eq!(body.len(), 1, "{species:?}");
            let faces = body[0].materials.iter();
            let faces = faces.filter(|material| matches!(material.kind, Kind::Face(_)));
            let has_face = matches!(species, Species::Hamster | Species::Rat);
            assert_eq!(faces.count(), usize::from(has_face), "{species:?}");
            let morphs = match species {
                Species::Cat => 6,
                Species::Snail => 3,
                _ => 0,
            };
            assert_eq!(wardrobe.morphs.len(), morphs, "{species:?}");
            let swings = wardrobe.pieces[0].swings.len();
            assert_eq!(swings > 0, species == Species::Rat, "{species:?}");
        }
    }

    #[test]
    #[ignore = "needs the files of the game"]
    fn a_bee_has_wings_for_flying_and_for_sitting() {
        let wardrobe = Wardrobe::open_animal("puddle_pond", 1024, Species::Bee);
        let wardrobe = wardrobe.unwrap().unwrap();
        let is_blurry = |outfit| {
            let outfit = wardrobe.dress(outfit, "");
            assert!(outfit.problems.is_empty(), "{:?}", outfit.problems);
            let wings = &outfit.worn[1].materials[0];
            matches!(wings.kind, Kind::Wings(_))
        };
        assert!(is_blurry("wings_landed=0") && !is_blurry("wings_landed=1"));
    }

    #[test]
    #[ignore = "needs the files of the game"]
    fn shopkeepers_stand_in_their_shops() {
        let map = Map::open("puddle_pond", 64).unwrap().unwrap();
        let expected = [
            (Species::Hamster, [395.6, -597.6, 690.7], 0.79, 256.0),
            (Species::Cat, [158.0, -2296.0, 1037.9], 1.94, 600.0),
            (Species::Rat, [-546.9, -549.2, 687.3], 1.0, 154.6),
        ];
        assert_eq!(map.keepers.len(), expected.len());
        for (keeper, (species, place, scale, radius)) in map.keepers.iter().zip(expected) {
            let (size, _, at) = keeper.place.to_scale_rotation_translation();
            assert_eq!(keeper.species, species);
            assert!(at.abs_diff_eq(Vec3::from_array(place), 1.0), "{keeper:?}");
            assert!((size.x - scale).abs() < 0.01, "{keeper:?}");
            assert!((keeper.reach.radius - radius).abs() < 1.0, "{keeper:?}");
        }
    }
}
