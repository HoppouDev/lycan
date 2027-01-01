//! Finds everything that stands on a map, in its scene and the prefabs that the scene uses.

mod keepers;
mod plants;
mod prefab;
mod walk;

use std::collections::HashMap;

use glam::{Affine3A, Vec3};
use serde_json::Value;

pub(crate) use self::keepers::Keepers;
pub use self::keepers::{Keeper, Reach};
use self::walk::Walk;
use crate::error::Error;
use crate::folders::Folders;
use crate::json::{list, numbers};
use crate::light::Light;
use crate::model::physics::Solid;
use crate::object::{Object, stem};
use crate::probe::Probe;
use crate::weather::Found;

/// Is how many models before another one are compared with it, because twins share a parent.
const MOST_TWINS: usize = 8;

/// Is a model that stands somewhere.
#[derive(Clone, Debug)]
pub(crate) struct Standing {
    pub(crate) model: String,
    /// Replaces all materials of the model.
    pub(crate) material: Option<String>,
    pub(crate) place: Affine3A,
    /// Is the number of its object, which drops of dew don't have.
    pub(crate) object: Option<usize>,
    /// Says whether it throws a shadow, if its material does.
    pub(crate) casts_shadow: bool,
}

impl Standing {
    /// Returns whether both look the same, so that one of them is enough.
    fn is_twin(&self, other: &Standing) -> bool {
        (&self.model, &self.material, self.place) == (&other.model, &other.material, other.place)
    }
}

/// Is a collider of an object.
#[derive(Clone, Debug)]
pub(crate) struct Collider {
    /// Is the number of its object.
    pub(crate) object: usize,
    pub(crate) form: Collides,
    /// Says whether it only notices who is in it.
    pub(crate) is_trigger: bool,
}

/// Is what others collide with.
#[derive(Clone, Debug)]
pub(crate) enum Collides {
    Solid(Solid),
    /// Has the name of a model, which knows its form.
    Model(String),
}

/// Has what a scene says about its map.
#[derive(Debug, Default)]
pub(crate) struct Scene {
    pub(crate) objects: Vec<Object>,
    /// Are the models of all objects.
    pub(crate) models: Vec<Standing>,
    pub(crate) colliders: Vec<Collider>,
    /// Are drops of water, which only show up after rain.
    pub(crate) dew: Vec<Standing>,
    /// Are the places where the game lets dandelions grow.
    pub(crate) dandelions: Vec<Affine3A>,
    pub(crate) keepers: Keepers,
    /// Is the file of the ground, and where its corner is.
    pub(crate) ground: Option<(String, Affine3A)>,
    /// Are the corners of the area where one can walk.
    pub(crate) bounds: Option<[Vec3; 2]>,
    pub(crate) light: Light,
    /// Is the material of the sky.
    pub(crate) sky: Option<String>,
    /// Are all probes with their priorities.
    pub(crate) probes: Vec<(i64, Probe<String>)>,
    /// Has the parts of the weather.
    pub(crate) weather: Found,
}

impl Scene {
    /// Reads the scene of a map, and adds what is broken in it to the problems.
    pub(crate) fn open(
        folders: &Folders,
        map: &str,
        problems: &mut Vec<String>,
    ) -> Result<Self, Error> {
        let file = folders.open(&format!("scenes/{map}.scene"), "scene")?;
        let json = file.json()?;
        let mut scene = Scene {
            bounds: bounds(&json["SceneProperties"]["NavMesh"]),
            ..Scene::default()
        };
        let mut walk = Walk::new(folders, &mut scene, problems);
        walk.visit_all(list(&json["GameObjects"]));
        if file.block("DBLO").is_ok() {
            match file.blob().and_then(plants::read) {
                Ok(plants) => scene.add_plants(plants),
                Err(e) => problems.push(format!("painted plants: {e}")),
            }
        }
        scene.models = without_twins(scene.models);
        Ok(scene)
    }

    /// Adds painted plants, which have no names in the scene.
    fn add_plants(&mut self, plants: Vec<(String, Affine3A)>) {
        let mut counts: HashMap<String, usize> = HashMap::new();
        for (model, place) in plants {
            let count = counts.entry(model.clone()).or_default();
            *count += 1;
            let name = format!("{} {count}", stem(&model));
            self.models.push(Standing {
                model,
                material: None,
                place,
                object: Some(self.objects.len()),
                casts_shadow: true,
            });
            let within = "Painted plants".to_owned();
            self.objects.push(Object::new(name, within, place));
        }
    }
}

/// Returns all models once, because water is drawn by two components at the same place.
fn without_twins(all: Vec<Standing>) -> Vec<Standing> {
    let mut models: Vec<Standing> = Vec::with_capacity(all.len());
    for model in all {
        let mut last = models.iter_mut().rev().take(MOST_TWINS);
        match last.find(|other| other.is_twin(&model)) {
            Some(twin) => twin.casts_shadow |= model.casts_shadow,
            None => models.push(model),
        }
    }
    models
}

/// Returns the corners of the area where one can walk, if the map sets them.
fn bounds(walkable: &Value) -> Option<[Vec3; 2]> {
    if walkable["CustomBounds"] != true {
        return None;
    }
    let corner = |name: &str| numbers(&walkable["Bounds"][name]).map(Vec3::from_array);
    corner("Mins").zip(corner("Maxs")).map(<[Vec3; 2]>::from)
}

#[cfg(test)]
mod tests {
    use std::{env, fs, process};

    use serde_json::json;

    use super::*;
    use crate::resource::tests::{file, wrap};

    fn model(id: &str, path: &str) -> Value {
        json!({ "__type": "Sandbox.ModelRenderer", "__guid": id, "__enabled": true, "Model": { "Path": path } })
    }

    #[test]
    fn a_model_can_go_without_a_shadow() {
        let objects = [Value::Null, "On".into(), "Off".into()].map(|kind: Value| {
            let mut shown = model("a", "a.vmdl");
            shown["RenderType"] = kind;
            json!({ "Components": [shown] })
        });
        let (mut scene, mut problems) = (Scene::default(), Vec::new());
        let folders = Folders::only(env::temp_dir());
        Walk::new(&folders, &mut scene, &mut problems).visit_all(&objects);
        let shadows = scene.models.iter().map(|model| model.casts_shadow);
        assert_eq!(shadows.collect::<Vec<_>>(), [true, true, false]);
    }

    #[test]
    #[ignore = "needs the files of the game"]
    fn dandelions_grow_where_the_game_lets_them() {
        let folders = Folders::find("puddle_pond").unwrap();
        let scene = Scene::open(&folders, "puddle_pond", &mut Vec::new()).unwrap();
        assert_eq!(scene.dandelions.len(), 8);
        let first = scene.dandelions[0].translation;
        let expected = Vec3::new(-3188.74, 1161.45, 667.68);
        assert!(first.abs_diff_eq(expected.into(), 0.01), "{first}");
    }

    #[test]
    #[ignore = "needs the files of the game"]
    fn leaves_of_large_trees_throw_no_shadow() {
        let folders = Folders::find("puddle_pond").unwrap();
        let scene = Scene::open(&folders, "puddle_pond", &mut Vec::new()).unwrap();
        let without = scene.models.iter().filter(|model| !model.casts_shadow);
        let without: Vec<_> = without.map(|model| model.model.as_str()).collect();
        assert!(without.contains(&"models/terrain_main_leaves.vmdl"));
        // Most mosses have a twin that throws one.
        let others = without.iter().filter(|model| !model.contains("moss"));
        assert_eq!((without.len(), others.count()), (21, 1));
    }

    #[test]
    fn twins_throw_a_shadow_if_one_of_them_does() {
        for twins in [[false, true], [true, false]] {
            let twins = twins.map(|casts_shadow| Standing {
                model: "pond.vmdl".to_owned(),
                material: None,
                place: Affine3A::IDENTITY,
                object: None,
                casts_shadow,
            });
            let left = without_twins(twins.into());
            let shadows = left.iter().map(|model| model.casts_shadow);
            assert_eq!(shadows.collect::<Vec<_>>(), [true]);
        }
    }

    #[test]
    fn instances_change_their_prefab() {
        let folder = env::temp_dir().join(format!("lycan_map-scene-{}", process::id()));
        fs::create_dir_all(folder.join("scenes")).unwrap();
        let write = |name: &str, json: &Value, blob: &[u8]| {
            let json = json.to_string();
            let bytes = file(&[("DATA", json.as_bytes()), ("DBLO", &wrap(blob))], b"");
            fs::write(folder.join(name), bytes).unwrap();
        };
        let prefab = json!({ "RootObject": {
            "__guid": "root", "Name": "moss", "Position": "0,0,0", "Scale": "1,1,1",
            "Components": [model("a", "a.vmdl"), model("b", "b.vmdl")],
            "Children": [{
                "__guid": "child", "Name": "leaf", "Position": "1,0,0", "Components": [], "Children": [],
            }],
        }});
        write("moss.prefab_c", &prefab, b"");
        let scene = json!({
            "GameObjects": [
                { "Name": "Environment", "Position": "10,0,0", "Rotation": "0,0,0.70710677,0.70710677", "Children": [{
                    "__Prefab": "moss.prefab",
                    "__PrefabInstancePatch": {
                        "AddedObjects": [{
                            "Parent": { "IdValue": "child" },
                            "ContainerProperty": "Components",
                            "Data": model("c", "c.vmdl"),
                        }],
                        "PropertyOverrides": [
                            { "Target": { "IdValue": "root" }, "Property": "Scale", "Value": "2,2,2" },
                            { "Target": { "IdValue": "root" }, "Property": "Name", "Value": "moss (1)" },
                        ],
                        "RemovedObjects": [{ "Id": { "IdValue": "a" } }],
                    },
                }]},
                { "Enabled": false, "Components": [model("d", "d.vmdl")] },
                { "Name": "zone", "Components": [
                    { "__type": "Sandbox.SphereCollider", "Center": "1,2,3", "Radius": 4, "IsTrigger": true },
                    { "__type": "Sandbox.ModelCollider", "Model": { "Path": "b.vmdl" }, "IsTrigger": false },
                    { "__type": "Sandbox.BoxCollider", "__enabled": false, "Center": "0,0,0", "Scale": "1,1,1" },
                ]},
                { "Components": [model("e", "models/dev/box.vmdl")] },
                { "Rotation": "0,0.70710677,0,0.70710677", "Components": [
                    { "__type": "Sandbox.DirectionalLight" },
                    { "__type": "Sandbox.SkyBox2D", "SkyMaterial": { "Path": "sky.vmat" } },
                    { "__type": "Sandbox.ColorAdjustments", "__enabled": false, "Brightness": 3 },
                ]},
            ],
            "SceneProperties": { "NavMesh": {
                "CustomBounds": true, "Bounds": { "Mins": "-1,-2,-3", "Maxs": "1,2,3" },
            }},
        });
        let mut plant = [1_u32, 1, 6].map(u32::to_le_bytes).concat();
        plant.extend(b"g.vmdl");
        plant.extend(1_u32.to_le_bytes());
        let numbers = [5.0_f32, 6.0, 7.0, 0.0, 0.0, 0.0, 1.0, 3.0];
        plant.extend(numbers.iter().flat_map(|number| number.to_le_bytes()));
        plant.push(0);
        write("scenes/pond.scene_c", &scene, &plant);

        let mut problems = Vec::new();
        let scene = Scene::open(&Folders::only(folder.clone()), "pond", &mut problems).unwrap();
        fs::remove_dir_all(folder).unwrap();
        assert!(problems.is_empty(), "{problems:?}");
        let names: Vec<&str> = scene.models.iter().map(|o| o.model.as_str()).collect();
        assert_eq!(names, ["b.vmdl", "c.vmdl", "g.vmdl"]);
        let numbers: Vec<_> = scene.models.iter().map(|model| model.object).collect();
        assert_eq!(numbers, [Some(0), Some(1), Some(3)]);
        let colliders = &scene.colliders[..];
        let [zone, wall] = colliders else {
            panic!("{colliders:?}");
        };
        assert!(zone.object == 2 && zone.is_trigger);
        let center = Vec3::new(1.0, 2.0, 3.0);
        let form = |collider: &Collider| matches!(collider.form, Collides::Solid(Solid::Capsule { ends, radius: 4.0 }) if ends == [center; 2]);
        assert!(form(zone));
        assert!(wall.object == 2 && !wall.is_trigger);
        assert!(matches!(&wall.form, Collides::Model(name) if name == "b.vmdl"));
        // What is off, only for the editor or without a model and a collider is no object.
        let objects = scene.objects.iter();
        let objects: Vec<_> = objects
            .map(|object| (&*object.name, &*object.within, object.parent))
            .collect();
        let expected = [
            ("moss (1)", "Environment", None),
            ("leaf", "Environment/moss (1)", Some(0)),
            ("zone", "", None),
            ("g 1", "Painted plants", None),
        ];
        assert_eq!(objects, expected);
        assert!(scene.objects[0].scale.abs_diff_eq(Vec3::splat(2.0), 1e-4));
        // The child is 1 away in an object that is twice as large and turned to the left.
        let corner = scene.models[1].place.transform_point3(Vec3::X);
        assert!(
            corner.abs_diff_eq(Vec3::new(10.0, 4.0, 0.0), 1e-4),
            "{corner}"
        );
        let plant = scene.models[2].place.transform_point3(Vec3::X);
        assert!(plant.abs_diff_eq(Vec3::new(8.0, 6.0, 7.0), 1e-4), "{plant}");
        // Its light goes straight down.
        assert!(scene.light.sun.unwrap().abs_diff_eq(Vec3::Z, 1e-4));
        assert_eq!(scene.light.brightness, 1.0);
        assert_eq!(scene.sky.as_deref(), Some("sky.vmat"));
        assert_eq!(
            scene.bounds,
            Some([Vec3::new(-1.0, -2.0, -3.0), Vec3::new(1.0, 2.0, 3.0)])
        );
    }

    #[test]
    fn objects_have_the_ids_of_the_running_game() {
        let folder = env::temp_dir().join(format!("lycan_map-ids-{}", process::id()));
        fs::create_dir_all(folder.join("scenes")).unwrap();
        let write = |name: &str, json: Value| {
            let bytes = file(&[("DATA", json.to_string().as_bytes())], b"");
            fs::write(folder.join(name), bytes).unwrap();
        };
        let collider = |id: &str| json!({ "__type": "Sandbox.BoxCollider", "__guid": id, "Center": "0,0,0", "Scale": "1,1,1" });
        write(
            "bud.prefab_c",
            json!({ "RootObject": { "__guid": "1", "Name": "bud", "Components": [collider("3")] } }),
        );
        let bud = json!({
            "__guid": "2", "__Prefab": "bud.prefab", "__PrefabIdToInstanceId": { "1": "2", "3": "4" },
        });
        let mut maker = model("7", "a.vmdl");
        maker["__type"] = "Sandbox.Prop".into();
        write(
            "moss.prefab_c",
            json!({ "RootObject": {
                "__guid": "5", "Name": "moss", "Position": "1,0,0",
                "Components": [model("6", "a.vmdl"), maker], "Children": [bud],
            }}),
        );
        let id = "00112233-4455-6677-8899-aabbccddeeff";
        write(
            "scenes/pond.scene_c",
            json!({ "GameObjects": [{ "Position": "9,0,0", "Children": [{
                "__guid": id, "__Prefab": "moss.prefab",
                "__PrefabIdToInstanceId": { "5": id, "6": "a", "2": "b", "4": "c" },
            }]}, { "Flags": 34816, "Components": [collider("8")] }]}),
        );

        let mut problems = Vec::new();
        let scene = Scene::open(&Folders::only(folder.clone()), "pond", &mut problems).unwrap();
        fs::remove_dir_all(folder).unwrap();
        // The game removes the last one, because only the editor has it.
        let [moss, bud] = scene.objects.as_slice() else {
            panic!("{:?}, {problems:?}", scene.objects);
        };
        let [moss, bud] = [moss, bud].map(|object| object.ids.as_ref().unwrap());
        // The first parts are numbers, whose bytes .NET keeps the other way around.
        let id = 0x3322_1100_5544_7766_8899_aabb_ccdd_eeff_u128;
        assert_eq!(moss.object, id.to_be_bytes());
        // A prop makes another component that shows it, which the scene has as well.
        assert_eq!(moss.models, [10_u128.to_be_bytes()]);
        assert!(moss.colliders.is_empty() && bud.models.is_empty());
        assert_eq!(moss.local.translation, Vec3::X.into());
        // Its ids were renamed by both prefabs.
        assert_eq!(bud.object, 11_u128.to_be_bytes());
        assert_eq!(bud.colliders, [12_u128.to_be_bytes()]);
    }
}
