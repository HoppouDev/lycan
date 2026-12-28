//! Finds everything that stands on a map, in its scene and the prefabs that the scene uses.

mod plants;
mod prefab;
mod walk;

use glam::{Affine3A, Vec3};
use serde_json::Value;

use self::walk::Walk;
use crate::error::Error;
use crate::folders::Folders;
use crate::json::{list, numbers};
use crate::light::Light;
use crate::probe::Probe;
use crate::resource::Resource;
use crate::weather::Found;

/// Is how many objects before another one are compared with it, because twins share a parent.
const MOST_TWINS: usize = 8;

/// Is a model that stands somewhere.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Object {
    pub(crate) model: String,
    /// Replaces all materials of the model.
    pub(crate) material: Option<String>,
    pub(crate) place: Affine3A,
}

/// Has what a scene says about its map.
#[derive(Debug, Default)]
pub(crate) struct Scene {
    pub(crate) objects: Vec<Object>,
    /// Are drops of water, which only show up after rain.
    pub(crate) dew: Vec<Object>,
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
        let path = folders.path(&format!("scenes/{map}.scene"));
        let file = Resource::open(&path.ok_or(Error::Missing("scene"))?)?;
        let json = file.json()?;
        let mut scene = Scene {
            bounds: bounds(&json["SceneProperties"]["NavMesh"]),
            ..Scene::default()
        };
        let mut walk = Walk::new(folders, &mut scene, problems);
        walk.visit_all(list(&json["GameObjects"]));
        if file.block("DBLO").is_ok() {
            match file.blob().and_then(plants::read) {
                Ok(plants) => scene.objects.extend(plants),
                Err(e) => problems.push(format!("painted plants: {e}")),
            }
        }
        scene.objects = without_twins(scene.objects);
        Ok(scene)
    }
}

/// Returns all objects once, because water is drawn by two components at the same place.
fn without_twins(all: Vec<Object>) -> Vec<Object> {
    let mut objects: Vec<Object> = Vec::with_capacity(all.len());
    for object in all {
        let mut last = objects.iter().rev().take(MOST_TWINS);
        if !last.any(|other| *other == object) {
            objects.push(object);
        }
    }
    objects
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
    fn instances_change_their_prefab() {
        let folder = env::temp_dir().join(format!("lycan_map-scene-{}", process::id()));
        fs::create_dir_all(folder.join("scenes")).unwrap();
        let write = |name: &str, json: &Value, blob: &[u8]| {
            let json = json.to_string();
            let bytes = file(&[("DATA", json.as_bytes()), ("DBLO", &wrap(blob))], b"");
            fs::write(folder.join(name), bytes).unwrap();
        };
        let prefab = json!({ "RootObject": {
            "__guid": "root", "Position": "0,0,0", "Scale": "1,1,1",
            "Components": [model("a", "a.vmdl"), model("b", "b.vmdl")],
            "Children": [{ "__guid": "child", "Position": "1,0,0", "Components": [], "Children": [] }],
        }});
        write("moss.prefab_c", &prefab, b"");
        let scene = json!({
            "GameObjects": [
                { "Position": "10,0,0", "Rotation": "0,0,0.70710677,0.70710677", "Children": [{
                    "__Prefab": "moss.prefab",
                    "__PrefabInstancePatch": {
                        "AddedObjects": [{
                            "Parent": { "IdValue": "child" },
                            "ContainerProperty": "Components",
                            "Data": model("c", "c.vmdl"),
                        }],
                        "PropertyOverrides": [{
                            "Target": { "IdValue": "root" }, "Property": "Scale", "Value": "2,2,2",
                        }],
                        "RemovedObjects": [{ "Id": { "IdValue": "a" } }],
                    },
                }]},
                { "Enabled": false, "Components": [model("d", "d.vmdl")] },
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
        let names: Vec<&str> = scene.objects.iter().map(|o| o.model.as_str()).collect();
        assert_eq!(names, ["b.vmdl", "c.vmdl", "g.vmdl"]);
        // The child is 1 away in an object that is twice as large and turned to the left.
        let corner = scene.objects[1].place.transform_point3(Vec3::X);
        assert!(
            corner.abs_diff_eq(Vec3::new(10.0, 4.0, 0.0), 1e-4),
            "{corner}"
        );
        let plant = scene.objects[2].place.transform_point3(Vec3::X);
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
}
