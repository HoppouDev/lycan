//! Finds the shopkeepers of a map, and where they notice people.

use glam::{Affine3A, Vec3};
use serde_json::Value;

use crate::character::{SHOWN, Species};
use crate::json::{list, path};
use crate::model::physics::Solid;

/// Is the component of an area around a shopkeeper, which names them.
const SHOP: &str = "ShopKeeperTrigger";
/// Is the component of other areas, which name everything that they tell about people.
const AREA: &str = "GameTrigger";

/// Is somebody who always stands at the same place, and reacts to people.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Keeper {
    /// Says what they look like.
    pub species: Species,
    /// Is where they stand, and how large they are.
    pub place: Affine3A,
    /// Is where they notice people.
    pub reach: Reach,
}

/// Has everything up to a distance from the line between two places on the map.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reach {
    /// Are where the line ends.
    pub ends: [Vec3; 2],
    /// Is the distance, which is 0 for nowhere.
    pub radius: f32,
}

/// Has what a scene says about shopkeepers.
#[derive(Debug, Default)]
pub(crate) struct Keepers {
    /// Are all of them, with the ids of their objects and of the ones that these are in.
    found: Vec<([String; 2], Species, Affine3A)>,
    /// Are all areas, with the id of an object that gets to know who is there.
    areas: Vec<(String, Reach)>,
}

impl Keepers {
    /// Adds a component of an object, if it is a shopkeeper or an area.
    pub(super) fn add(&mut self, component: &Value, object: &Value, place: Affine3A, parent: &str) {
        let kind = component["__type"].as_str().unwrap_or_default();
        if kind == SHOWN {
            let model = path(&component["Model"]);
            if let Some(species) = model.and_then(Species::of_keeper) {
                let id = object["__guid"].as_str().unwrap_or_default();
                let ids = [id, parent].map(str::to_owned);
                self.found.push((ids, species, place));
            }
            return;
        }
        let told: Vec<&Value> = match kind.rsplit('.').next() {
            Some(SHOP) => vec![&component["ShopKeeper"]],
            Some(AREA) => {
                let targets = list(&component["Targets"]).iter();
                targets.map(|target| &target["Value"]).collect()
            }
            _ => return,
        };
        let Some(reach) = reach(object, place) else {
            return;
        };
        let told = told.iter().filter_map(|told| told["go"].as_str());
        self.areas
            .extend(told.map(|object| (object.to_owned(), reach)));
    }

    /// Returns all shopkeepers with their areas.
    pub(crate) fn all(&self) -> impl Iterator<Item = Keeper> {
        self.found.iter().map(|(ids, species, place)| {
            let area = self.areas.iter().find(|(told, _)| ids.contains(told));
            Keeper {
                species: *species,
                place: *place,
                reach: area.map_or(Reach::nowhere(place.translation.into()), |(_, reach)| {
                    *reach
                }),
            }
        })
    }
}

impl Reach {
    /// Returns an area in which nobody can be.
    const fn nowhere(place: Vec3) -> Self {
        Reach {
            ends: [place; 2],
            radius: 0.0,
        }
    }
}

/// Returns the area of an object that is round.
fn reach(object: &Value, place: Affine3A) -> Option<Reach> {
    let mut solids = list(&object["Components"]).iter().filter_map(Solid::read);
    solids.find_map(|solid| match solid.ok()? {
        Solid::Capsule { ends, radius } => Some(Reach {
            ends: ends.map(|end| place.transform_point3(end)),
            radius: radius * place.to_scale_rotation_translation().0.max_element(),
        }),
        Solid::Box { .. } => None,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_keeper_has_the_area_that_names_them() {
        let mut keepers = Keepers::default();
        let mut add = |object: Value, place, parent| {
            for component in list(&object["Components"]) {
                keepers.add(component, &object, place, parent);
            }
        };
        let shown = |id: &str, model: &str| json!({ "__guid": id, "Components": [{ "__type": SHOWN, "Model": { "Path": model } }] });
        let area = |kind: &str, field: &str, value: Value| {
            json!({ "Components": [
                { "__type": format!("Sandbox.{kind}"), field: value },
                { "__type": "Sandbox.SphereCollider", "Center": "1,0,0", "Radius": 10 },
            ] })
        };
        let far = Affine3A::from_translation(Vec3::Y);
        add(shown("a", "models/rat.vmdl"), far, "shop");
        add(shown("b", "source/cat/cat.vmdl"), far, "place");
        add(shown("c", "models/hamster.vmdl"), far, "");
        add(shown("d", "models/animals/duck.vmdl"), far, "");
        let twice = Affine3A::from_scale(Vec3::splat(2.0));
        add(area(SHOP, "ShopKeeper", json!({ "go": "a" })), twice, "");
        let targets = json!([{ "Value": { "go": "other" } }, { "Value": { "go": "place" } }]);
        add(area(AREA, "Targets", targets), far, "");

        let keepers: Vec<_> = keepers.all().collect();
        let species = keepers.iter().map(|keeper| keeper.species);
        let expected = [Species::Rat, Species::Cat, Species::Hamster];
        assert!(species.eq(expected));
        let reaches = keepers.iter().map(|keeper| keeper.reach);
        let reaches = reaches.map(|reach| (reach.ends[0], reach.radius));
        let expected = [
            (Vec3::X * 2.0, 20.0),
            (Vec3::new(1.0, 1.0, 0.0), 10.0),
            (Vec3::Y, 0.0),
        ];
        assert!(reaches.eq(expected));
    }
}
