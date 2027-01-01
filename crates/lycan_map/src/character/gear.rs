//! Reads what characters hold, such as fishing rods.

use glam::{Affine3A, EulerRot, Quat, Vec3};
use rayon::prelude::*;

use super::fish::Catch;
use super::keep;
use super::prefab::Prefab;
use crate::error::Error;
use crate::folders::Folders;
use crate::json::{path, transform};
use crate::material::{Bend, Kind};
use crate::mesh::Mesh;
use crate::model::bones::{self, Bone};
use crate::model::{self, Part};
use crate::names::Names;

/// Is the folder with everything that players can buy for fishing.
const UPGRADES: &str = "data/upgrades";
/// Is the prefab that shows all rods, each with a model of its own.
const ROD: &str = "prefabs/items/fishingrod.prefab";
/// Is the prefab of the top of a dandelion, with which people fly.
const DANDELION: &str = "prefabs/gameplay/entities/dandelion.prefab";
/// Is the prefab of a launcher for fireworks.
const LAUNCHER: &str = "prefabs/items/firework_launcher.prefab";
/// Is the component of a launcher that says how hands hold it.
const LAUNCHING: &str = "Sandbox.Gameplay.Player.MouseItems.MouseItemFirework";
/// Is the component of something to hold that says where it is while nobody does.
const HELD: &str = "Sandbox.Gameplay.Equipment.EquippableInstance";
/// Is the component of a rod that moves its bobber.
const FISHING: &str = "Sandbox.Gameplay.Fishing.EquippableLogicFishingRod";
/// Is the bone of bodies and rods at which hands hold them.
const HAND: &str = "hand_R";
/// Is the bone of bodies at which they hold fish.
const FISH: &str = "fish_parent";
/// Is the place on the body for everything that is not in a hand.
const BACK: &str = "holster_back";

/// Is something that a character can have in their hands, and that no bones move.
#[derive(Clone, Debug, PartialEq)]
pub struct Thing {
    /// Is its name in recordings, such as `upgrades.rod_1`.
    pub name: String,
    /// Are its meshes, each of which has a material of its own.
    ///
    /// A rod is seen from the hand that holds it, and a bobber from its place.
    pub parts: Vec<Mesh>,
    /// Says how large it is and how people hold it, if it is a fish.
    pub catch: Option<Catch>,
    /// Are the numbers of the materials of its parts.
    pub(super) materials: Vec<usize>,
}

impl Thing {
    /// Is the name of the top of a dandelion, seen from where it grows.
    pub const DANDELION: &str = "dandelion";
    /// Is the name of a launcher for fireworks, seen from its foot.
    pub const LAUNCHER: &str = "firework_launcher";

    /// Creates something to hold without files.
    #[must_use]
    pub fn new(name: &str, parts: Vec<Mesh>) -> Self {
        Thing {
            name: name.to_owned(),
            parts,
            catch: None,
            materials: Vec::new(),
        }
    }
}

/// Says where rods, their bobbers and fish are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grip {
    /// Is the number of the bone of the body that holds them.
    pub hand: usize,
    /// Is the number of the bone of the body that holds fish.
    pub fish: usize,
    /// Is the number of the attachment on the back, where they are otherwise.
    pub back: usize,
    /// Is where the hand would be that holds a rod on the back, seen from there.
    pub stowed: Affine3A,
    /// Is where the bobber hangs while nobody fishes, seen from the hand that holds the rod.
    pub bobber: Affine3A,
    /// Is where a launcher is, seen from the hand that holds it.
    pub launcher: Affine3A,
}

/// Is a thing whose materials only have names.
pub(super) struct Item {
    pub(super) name: String,
    pub(super) parts: Vec<Part>,
    /// Says how a fish is held and how it bends.
    pub(super) fish: Option<(Catch, Bend)>,
}

impl Item {
    /// Gives numbers to the materials.
    pub(super) fn thing(
        self,
        folders: &Folders,
        names: &mut Names,
        problems: &mut Vec<String>,
    ) -> Thing {
        let mut thing = Thing::new(&self.name, Vec::new());
        thing.catch = self.fish.map(|(catch, _)| catch);
        for mut part in self.parts {
            if let Some((material, paint)) = names.material(folders, &part.material, problems) {
                paint.dress(&mut part.mesh);
                let mut material = *material;
                if let Some((_, bend)) = self.fish {
                    let (number, own) = names.copy(material);
                    material = number;
                    if let Kind::Fish(fish) = &mut own.kind {
                        fish.bend = bend;
                    }
                }
                thing.materials.push(material);
                thing.parts.push(part.mesh);
            }
        }
        thing
    }
}

/// Reads everything that characters can hold.
pub(super) fn read_all(folders: &Folders, problems: &mut Vec<String>) -> Vec<Item> {
    let names = folders.all(UPGRADES, "upg");
    let items = names
        .par_iter()
        .map(|name| (name.as_str(), upgrade(folders, name)));
    let mut items: Vec<_> = keep(problems, items.collect())
        .into_iter()
        .flatten()
        .collect();
    let others = [(Thing::DANDELION, DANDELION), (Thing::LAUNCHER, LAUNCHER)];
    let others = others.map(|(name, file)| {
        let item = prefab(folders, file).map(|parts| Item {
            name: name.to_owned(),
            parts,
            fish: None,
        });
        (file, item)
    });
    items.extend(keep(problems, others.into()));
    items
}

/// Reads something to buy, if it can be seen.
fn upgrade(folders: &Folders, name: &str) -> Result<Option<Item>, Error> {
    let upgrade = folders.open(name, "upgrade")?.json()?;
    let model = path(&upgrade["DisplayModelVmdl"]).unwrap_or_default();
    let parts = match upgrade["category"].as_str() {
        Some("ROD") => rod(folders, model)?,
        Some("BOBBER") => prefab(
            folders,
            upgrade["DisplayModel"]["prefab"]
                .as_str()
                .unwrap_or_default(),
        )?,
        _ => return Ok(None),
    };
    let name = upgrade["nameId"].as_str().ok_or(Error::Missing("name"))?;
    Ok(Some(Item {
        name: name.to_owned(),
        parts,
        fish: None,
    }))
}

/// Reads the model of a rod, seen from the hand that holds it.
fn rod(folders: &Folders, name: &str) -> Result<Vec<Part>, Error> {
    let file = folders.open(name, "model")?;
    let hand = hand(&bones::skeleton(&file)?)?;
    let from_hand = hand.inverse();
    let mut parts = model::read(&file)?;
    for part in &mut parts {
        part.mesh = part.mesh.turned(from_hand);
    }
    Ok(parts)
}

/// Reads all models in a prefab.
fn prefab(folders: &Folders, name: &str) -> Result<Vec<Part>, Error> {
    let file = folders.open(name, "prefab")?.json()?;
    let prefab = Prefab::new(&file["RootObject"]);
    let mut parts = Vec::new();
    for (object, shown) in prefab.all(super::PLAIN) {
        let model = path(&shown["Model"]).unwrap_or_default();
        for mut part in model::read(&folders.open(model, "model")?)? {
            part.mesh = part.mesh.turned(object.place);
            parts.push(part);
        }
    }
    Ok(parts)
}

/// Returns where the hand is on something to hold.
fn hand(bones: &[Bone]) -> Result<Affine3A, Error> {
    let hand = bones.iter().position(|bone| bone.name == HAND);
    hand.map(|hand| place(bones, hand))
        .ok_or(Error::Missing(HAND))
}

/// Returns where a bone is, seen from the whole model.
fn place(bones: &[Bone], bone: usize) -> Affine3A {
    let mut at = Affine3A::IDENTITY;
    let mut next = Some(bone);
    // Each bone hangs on an earlier one, so this ends.
    while let Some(bone) = next.map(|bone| &bones[bone]) {
        at = Affine3A::from_rotation_translation(bone.turn, bone.place) * at;
        next = bone.parent;
    }
    at
}

/// Reads where a launcher is, seen from the hand that holds it.
fn launcher(folders: &Folders) -> Result<Affine3A, Error> {
    let file = folders.open(LAUNCHER, "prefab")?.json()?;
    let held = Prefab::new(&file["RootObject"]).first(LAUNCHING)?;
    let numbers = |name| {
        let text = held[name].as_str().unwrap_or_default();
        let mut numbers = text.split(',').map(|part| part.trim().parse::<f32>());
        let mut next = || numbers.next()?.ok().filter(|number| number.is_finite());
        Some(Vec3::new(next()?, next()?, next()?))
    };
    let place = numbers("HoldPosition").ok_or(Error::Missing("place in the hand"))?;
    let angles = numbers("HoldRotation").ok_or(Error::Missing("turn in the hand"))?;
    let [pitch, yaw, roll] = angles.to_array().map(f32::to_radians);
    let turn = Quat::from_euler(EulerRot::ZYX, yaw, pitch, roll);
    Ok(Affine3A::from_rotation_translation(turn, place))
}

impl Grip {
    /// Reads where a body with these bones and places has its rod.
    pub(super) fn read(
        folders: &Folders,
        body: &[Bone],
        attachments: &[Bone],
    ) -> Result<Self, Error> {
        let file = folders.open(ROD, "prefab")?.json()?;
        let rod = Prefab::new(&file["RootObject"]);
        let origin = rod.object(&rod.first(HELD)?["HolsterOrigin"]);
        let origin = origin.ok_or(Error::Missing("place on the back"))?;
        let bobber = rod.object(&rod.first(FISHING)?["bobberRestPoint"]);
        let bobber = bobber.ok_or(Error::Missing("place of the bobber"))?;
        // Older versions of the game have none, but still have rods.
        let launcher = launcher(folders).unwrap_or(Affine3A::IDENTITY);
        let shown = rod.first(super::SHOWN)?;
        let model = folders.open(path(&shown["Model"]).unwrap_or_default(), "model")?;
        let find = |bones: &[Bone], name| {
            let found = bones.iter().position(|bone| bone.name == name);
            found.ok_or(Error::Missing(name))
        };
        Ok(Grip {
            hand: find(body, HAND)?,
            fish: find(body, FISH)?,
            back: find(attachments, BACK)?,
            stowed: origin.place.inverse() * hand(&bones::skeleton(&model)?)?,
            // It is below the hand in the prefab as well.
            bobber: transform(bobber.value),
            launcher,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bone_is_where_all_above_it_lead() {
        let bone = |name: &str, parent, place, turn| Bone {
            name: name.to_owned(),
            parent,
            place,
            turn,
        };
        let quarter = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        let bones = [
            bone("root", None, Vec3::X, quarter),
            bone(HAND, Some(0), Vec3::X * 2.0, Quat::IDENTITY),
        ];
        let at = hand(&bones).unwrap();
        assert!(
            at.translation
                .abs_diff_eq(Vec3::new(1.0, 2.0, 0.0).into(), 1e-6)
        );
        assert!(hand(&bones[..1]).is_err());
    }
}
