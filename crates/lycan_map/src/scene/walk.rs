//! Goes through all objects of a scene, and the prefabs that they come from.

use std::collections::HashMap;

use glam::Affine3A;
use serde_json::Value;

use super::prefab::patch;
use super::{Object, Scene};
use crate::error::Error;
use crate::folders::Folders;
use crate::json::{list, path, transform};
use crate::probe::Probe;
use crate::resource::Resource;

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

/// Goes through all objects of a scene.
pub(super) struct Walk<'a> {
    folders: &'a Folders,
    prefabs: HashMap<String, Option<Value>>,
    scene: &'a mut Scene,
    problems: &'a mut Vec<String>,
}

impl<'a> Walk<'a> {
    /// Creates a walk that adds what it finds to a scene.
    pub(super) fn new(
        folders: &'a Folders,
        scene: &'a mut Scene,
        problems: &'a mut Vec<String>,
    ) -> Self {
        Walk {
            folders,
            prefabs: HashMap::new(),
            scene,
            problems,
        }
    }

    /// Adds these objects and everything in them.
    pub(super) fn visit_all(&mut self, objects: &[Value]) {
        for object in objects {
            self.visit(object, Affine3A::IDENTITY, DEEPEST);
        }
    }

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
        self.scene.probes.extend(Probe::read(component, place));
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
