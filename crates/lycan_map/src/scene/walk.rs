//! Goes through all objects of a scene, and the prefabs that they come from.

use std::collections::HashMap;

use glam::Affine3A;
use serde_json::Value;

use super::prefab::patch;
use super::{Collider, Collides, Scene, Standing};
use crate::error::Error;
use crate::folders::Folders;
use crate::json::{casts_shadow, id, list, path, transform};
use crate::model::physics::Solid;
use crate::object::{Ids, Object, join};
use crate::probe::Probe;

/// Are the components that show a model which never moves.
const SHOWN: [&str; 3] = [
    "Sandbox.ModelRenderer",
    "Sandbox.Prop",
    "Sandbox.Util.WaterDrawer",
];
/// Are in the names of models that are no part of the map.
///
/// These are helpers of the editor, animals and effects.
const HIDDEN: [&str; 3] = ["models/dev/", "/animals/", "models/fx/"];
/// Starts the names of effects that are drops of water.
const DEW: &str = "models/fx/dew_";
/// Is the component that lets the top of a dandelion grow.
const DANDELION: &str = "Sandbox.Movement.Dandelion.DandelionSpawn";
/// Is the flag of objects that the game removes as soon as it has loaded them.
const EDITOR_ONLY: u64 = 0x800;
/// Is how deep prefabs can be in each other, which ends those that contain themselves.
const DEEPEST: usize = 16;

/// Is the object that others are in.
#[derive(Clone, Copy)]
struct Parent<'a> {
    id: &'a str,
    place: Affine3A,
    /// Has its name after those of what it is in itself.
    names: &'a str,
    /// Is the number of the last object above that has a model or a collider.
    object: Option<usize>,
}

/// Goes through all objects of a scene.
pub(super) struct Walk<'a> {
    folders: &'a Folders,
    prefabs: HashMap<String, Option<Value>>,
    /// Has the new ids for those in a prefab, for each instance that the walk is in.
    renamed: Vec<Value>,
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
            renamed: Vec::new(),
            scene,
            problems,
        }
    }

    /// Adds these objects and everything in them.
    pub(super) fn visit_all(&mut self, objects: &[Value]) {
        let scene = Parent {
            id: "",
            place: Affine3A::IDENTITY,
            names: "",
            object: None,
        };
        for object in objects {
            self.visit(object, scene, DEEPEST);
        }
    }

    fn visit(&mut self, object: &Value, parent: Parent, depth: usize) {
        let Some(depth) = depth.checked_sub(1) else {
            return;
        };
        // An instance has an id of its own, and not the one that its prefab names.
        let id = object["__guid"].as_str().unwrap_or_default();
        let own = self.id(object).unwrap_or_default();
        let renamed = object["__PrefabIdToInstanceId"].clone();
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
        let flags = object["Flags"].as_u64().unwrap_or_default();
        if object["Enabled"] == false || flags & EDITOR_ONLY != 0 {
            return;
        }
        // Plain objects have none, which changes nothing.
        self.renamed.push(renamed);
        let local = transform(object);
        let place = parent.place * local;
        let mut ids = Ids {
            object: own,
            local,
            models: Vec::new(),
            colliders: Vec::new(),
            landscape: None,
        };
        let number = self.scene.objects.len();
        let mut is_known = false;
        for component in list(&object["Components"]) {
            if self.add(component, place, number) {
                is_known = true;
                // This one makes others, which have ids of their own.
                if component["__type"] != "Sandbox.Prop" {
                    ids.models.extend(self.id(component));
                }
            }
            if self.add_collider(component, number) {
                is_known = true;
                ids.colliders.extend(self.id(component));
            }
            if component["__enabled"] != false {
                self.scene.weather.add(component, place, id, parent.id);
                self.scene.keepers.add(component, object, place, parent.id);
            }
        }
        let name = object["Name"].as_str().unwrap_or("Object");
        if is_known {
            self.scene.objects.push(Object {
                parent: parent.object,
                ids: Some(ids),
                ..Object::new(name.to_owned(), parent.names.to_owned(), place)
            });
        }
        let names = join(parent.names, name);
        let this = Parent {
            id,
            place,
            names: &names,
            object: is_known.then_some(number).or(parent.object),
        };
        // Children of a prefab can be prefabs too, but plain ones never end up in themselves.
        for child in list(&object["Children"]) {
            let depth = depth + usize::from(child["__Prefab"].is_null());
            self.visit(child, this, depth);
        }
        self.renamed.pop();
    }

    /// Returns the id that an object or component has in the running game.
    fn id(&self, value: &Value) -> Option<[u8; 16]> {
        let own = value["__guid"].as_str()?;
        // Whatever a prefab in a prefab renames gets renamed again by the outer one.
        let renamed = self.renamed.iter().rev();
        id(renamed.fold(own, |id, names| names[id].as_str().unwrap_or(id)))
    }

    /// Returns the object that a prefab describes.
    fn prefab(&mut self, name: &str) -> Option<Value> {
        if let Some(known) = self.prefabs.get(name) {
            return known.clone();
        }
        let read = || {
            let file = self.folders.open(name, "file")?;
            Ok::<_, Error>(file.json()?["RootObject"].take())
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

    /// Adds a component of the object with this number if it is a collider, and returns whether it is.
    fn add_collider(&mut self, component: &Value, object: usize) -> bool {
        if component["__enabled"] == false {
            return false;
        }
        let form = if component["__type"] == "Sandbox.ModelCollider" {
            path(&component["Model"]).map(|model| Collides::Model(model.to_owned()))
        } else {
            match Solid::read(component) {
                Some(Err(e)) => {
                    self.problems.push(format!("a collider: {e}"));
                    None
                }
                solid => solid.and_then(Result::ok).map(Collides::Solid),
            }
        };
        let Some(form) = form else {
            return false;
        };
        self.scene.colliders.push(Collider {
            object,
            form,
            is_trigger: component["IsTrigger"] == true,
        });
        true
    }

    /// Adds a component of the object with this number, and returns whether that shows a model.
    fn add(&mut self, component: &Value, place: Affine3A, object: usize) -> bool {
        let kind = component["__type"].as_str().unwrap_or_default();
        if component["__enabled"] == false {
            return false;
        }
        if kind == "Sandbox.Terrain" {
            let ground = path(&component["Storage"]).map(|name| (name.to_owned(), place));
            self.scene.ground = ground.or(self.scene.ground.take());
        }
        if kind == "Sandbox.SkyBox2D" {
            let sky = path(&component["SkyMaterial"]).map(str::to_owned);
            self.scene.sky = sky.or(self.scene.sky.take());
        }
        if kind == DANDELION {
            self.scene.dandelions.push(place);
        }
        self.scene.light.read(component, place);
        self.scene.probes.extend(Probe::read(component, place));
        let Some(model) = path(&component["Model"]).filter(|_| SHOWN.contains(&kind)) else {
            return false;
        };
        let is_dew = model.starts_with(DEW);
        let is_hidden = !is_dew && HIDDEN.iter().any(|part| model.contains(part));
        if is_hidden || component["RenderType"] == "ShadowsOnly" {
            return false;
        }
        let models = match is_dew {
            true => &mut self.scene.dew,
            false => &mut self.scene.models,
        };
        models.push(Standing {
            model: model.to_owned(),
            material: path(&component["MaterialOverride"]).map(str::to_owned),
            place,
            object: (!is_dew).then_some(object),
            casts_shadow: casts_shadow(component),
        });
        !is_dew
    }
}
