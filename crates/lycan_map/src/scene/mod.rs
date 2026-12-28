//! Finds everything that stands on a map, in its scene and the prefabs that the scene uses.

use std::collections::HashMap;

use glam::{Affine3A, Quat, Vec3};
use serde_json::Value;

use crate::folders::Folders;
use crate::light::Light;
use crate::resource::{Error, Reader, Resource, blob};

/// Are the components that show a model which never moves.
const SHOWN: [&str; 3] = [
    "Sandbox.ModelRenderer",
    "Sandbox.Prop",
    "Sandbox.Util.WaterDrawer",
];
/// Are in the names of models that are no part of the map.
///
/// These are helpers of the editor, animals and drops of water.
const HIDDEN: [&str; 3] = ["models/dev/", "/animals/", "models/fx/"];
/// Is how deep prefabs can be in each other, which ends those that contain themselves.
const DEEPEST: usize = 16;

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
    /// Is the file of the ground, and where its corner is.
    pub(crate) ground: Option<(String, Affine3A)>,
    /// Are the corners of the area where one can walk.
    pub(crate) bounds: Option<[Vec3; 2]>,
    pub(crate) light: Light,
    /// Is the material of the sky.
    pub(crate) sky: Option<String>,
}

impl Scene {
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
        let mut walk = Walk {
            folders,
            prefabs: HashMap::new(),
            scene: &mut scene,
            problems,
        };
        for object in list(&json["GameObjects"]) {
            walk.visit(object, Affine3A::IDENTITY, DEEPEST);
        }
        if file.block("DBLO").is_ok() {
            match blob(&file).and_then(plants) {
                Ok(plants) => scene.objects.extend(plants),
                Err(e) => problems.push(format!("painted plants: {e}")),
            }
        }
        // Water is drawn by two components at the same place.
        let mut objects: Vec<Object> = Vec::with_capacity(scene.objects.len());
        for object in scene.objects {
            let last = objects.iter().rev().take(MOST_TWINS);
            if !last.into_iter().any(|other| *other == object) {
                objects.push(object);
            }
        }
        scene.objects = objects;
        Ok(scene)
    }
}

/// Is how many objects before another one are compared with it, because twins share a parent.
const MOST_TWINS: usize = 8;

/// Goes through all objects of a scene.
struct Walk<'a> {
    folders: &'a Folders,
    prefabs: HashMap<String, Option<Value>>,
    scene: &'a mut Scene,
    problems: &'a mut Vec<String>,
}

impl Walk<'_> {
    fn visit(&mut self, object: &Value, parent: Affine3A, depth: usize) {
        let Some(depth) = depth.checked_sub(1) else {
            return;
        };
        let instance;
        let object = match path(&object["__Prefab"]) {
            None => object,
            Some(name) => {
                let Some(mut root) = self.prefab(name) else {
                    return;
                };
                patch(&mut root, &object["__PrefabInstancePatch"]);
                instance = root;
                &instance
            }
        };
        if object["Enabled"] == false {
            return;
        }
        let place = parent * transform(object);
        for component in list(&object["Components"]) {
            self.add(component, place);
        }
        // Children of a prefab can be prefabs too, but plain ones never end up in themselves.
        for child in list(&object["Children"]) {
            let depth = depth + usize::from(child["__Prefab"].is_null());
            self.visit(child, place, depth);
        }
    }

    /// Returns the object that a prefab describes.
    fn prefab(&mut self, name: &str) -> Option<Value> {
        if let Some(known) = self.prefabs.get(name) {
            return known.clone();
        }
        let read = || {
            let path = self.folders.path(name).ok_or(Error::Missing("file"))?;
            Ok::<_, Error>(Resource::open(&path)?.json()?["RootObject"].take())
        };
        let root = match read() {
            Ok(root) => Some(root),
            Err(e) => {
                self.problems.push(format!("{name}: {e}"));
                None
            }
        };
        self.prefabs.insert(name.to_owned(), root.clone());
        root
    }

    fn add(&mut self, component: &Value, place: Affine3A) {
        let kind = component["__type"].as_str().unwrap_or_default();
        if component["__enabled"] == false {
            return;
        }
        if kind == "Sandbox.Terrain" {
            let ground = path(&component["Storage"]).map(|name| (name.to_owned(), place));
            self.scene.ground = ground.or(self.scene.ground.take());
        }
        if kind == "Sandbox.SkyBox2D" {
            let sky = path(&component["SkyMaterial"]).map(str::to_owned);
            self.scene.sky = sky.or(self.scene.sky.take());
        }
        self.scene.light.read(component, place);
        let Some(model) = path(&component["Model"]).filter(|_| SHOWN.contains(&kind)) else {
            return;
        };
        let is_hidden = HIDDEN.iter().any(|part| model.contains(part));
        if !is_hidden && component["RenderType"] != "ShadowsOnly" {
            self.scene.objects.push(Object {
                model: model.to_owned(),
                material: path(&component["MaterialOverride"]).map(str::to_owned),
                place,
            });
        }
    }
}

/// Changes a prefab as one of its instances says.
fn patch(root: &mut Value, patch: &Value) {
    let id = |target: &Value| target["IdValue"].as_str().unwrap_or_default().to_owned();
    for added in list(&patch["AddedObjects"]) {
        let container = added["ContainerProperty"].as_str().unwrap_or_default();
        let parent = find(root, &id(&added["Parent"]));
        let siblings = parent.and_then(|parent| parent.get_mut(container)?.as_array_mut());
        if let Some(siblings) = siblings {
            siblings.push(added["Data"].clone());
        }
    }
    for change in list(&patch["PropertyOverrides"]) {
        let target = find(root, &id(&change["Target"])).and_then(Value::as_object_mut);
        if let Some((target, name)) = target.zip(change["Property"].as_str()) {
            target.insert(name.to_owned(), change["Value"].clone());
        }
    }
    for removed in list(&patch["RemovedObjects"]) {
        // An object that is off is the same as none, and its parent need not be searched.
        if let Some(target) = find(root, &id(&removed["Id"])).and_then(Value::as_object_mut) {
            target.insert("Enabled".to_owned(), Value::from(false));
            target.insert("__enabled".to_owned(), Value::from(false));
        }
    }
}

/// Returns the object or component with this id.
fn find<'a>(object: &'a mut Value, id: &str) -> Option<&'a mut Value> {
    if object["__guid"] == id {
        return Some(object);
    }
    let fields = object.as_object_mut()?.iter_mut();
    let lists = fields.filter(|(name, _)| matches!(name.as_str(), "Components" | "Children"));
    let parts = lists.filter_map(|(_, list)| list.as_array_mut()).flatten();
    parts.into_iter().find_map(|part| find(part, id))
}

fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

/// Returns the name of a file, which older files have without its id.
fn path(value: &Value) -> Option<&str> {
    value["Path"].as_str().or(value.as_str())
}

/// Reads numbers with commas in between.
pub(crate) fn numbers<const N: usize>(value: &Value) -> Option<[f32; N]> {
    let numbers = value.as_str()?.split(',');
    let numbers: Option<Vec<f32>> = numbers.map(|number| number.trim().parse().ok()).collect();
    numbers?.try_into().ok()
}

/// Returns a rotation, which is none for numbers that can't be one.
fn turn(numbers: [f32; 4]) -> Quat {
    let turn = Quat::from_array(numbers).normalize();
    if turn.is_finite() {
        turn
    } else {
        Quat::IDENTITY
    }
}

fn transform(object: &Value) -> Affine3A {
    let scale = numbers(&object["Scale"]).map_or(Vec3::ONE, Vec3::from_array);
    let turn = numbers(&object["Rotation"]).map_or(Quat::IDENTITY, turn);
    let place = numbers(&object["Position"]).map_or(Vec3::ZERO, Vec3::from_array);
    Affine3A::from_scale_rotation_translation(scale, turn, place)
}

fn bounds(walkable: &Value) -> Option<[Vec3; 2]> {
    if walkable["CustomBounds"] != true {
        return None;
    }
    let corner = |name: &str| numbers(&walkable["Bounds"][name]).map(Vec3::from_array);
    corner("Mins").zip(corner("Maxs")).map(<[Vec3; 2]>::from)
}

/// Reads the plants that were painted on the ground, which are no objects of the scene.
fn plants(blob: &[u8]) -> Result<Vec<Object>, Error> {
    let mut reader = Reader::new(blob);
    // The version comes first.
    reader.u32()?;
    let mut plants = Vec::new();
    for _ in 0..reader.u32()? {
        let model = reader.text()?;
        for _ in 0..reader.u32()? {
            let place = Vec3::from_array(reader.f32s()?);
            let turn = turn(reader.f32s()?);
            let [scale] = reader.f32s()?;
            // The last byte is only for the editor.
            reader.take(1)?;
            plants.push(Object {
                model: model.to_owned(),
                material: None,
                place: Affine3A::from_scale_rotation_translation(Vec3::splat(scale), turn, place),
            });
        }
    }
    Ok(plants)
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
