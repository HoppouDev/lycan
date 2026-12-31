//! Builds a model for each piece of a landscape, so that the running game can have them as objects of their own.

use heatel::kv3::Value;
use rayon::prelude::*;
use serde_json::{Value as Json, json};

use crate::error::Error;
use crate::folders::Folders;
use crate::json::{self, id_text, list, path, set_transform};
use crate::kv3;
use crate::model::raw::{self, Raw};
use crate::names::Names;
use crate::object::{Ids, Object, Owner, made_up, stem};
use crate::pieces::{Copies, take_apart};
use crate::resource::Resource;
use crate::scene::Scene;

/// Is the form in which objects are described here, because the game converts older ones.
const VERSION: u32 = 2;
/// Is the flag of objects that others don't get when they join.
const NOT_NETWORKED: u32 = 0x100;
/// Is the network mode of objects that others never get.
const NEVER: u32 = 0;

/// Is one of the different pieces of a landscape with all of its copies.
#[derive(Clone, Debug)]
pub struct Fragment {
    /// Is the id of the object that has all copies in it.
    pub object: [u8; 16],
    /// Is the name of the model that all copies have.
    pub name: String,
    /// Is the file of this model, in the form of those that the game compiles.
    pub model: Vec<u8>,
    /// Describes the object with all copies, like a scene of the game.
    pub json: String,
    /// Are the ids of all copies.
    pub copies: Vec<[u8; 16]>,
}

impl Fragment {
    /// Takes the landscape with this id apart, which is on the map with this name.
    ///
    /// All fragments belong into its object, where they replace what it shows and what others collide with.
    ///
    /// # Errors
    ///
    /// Fails when a file can't be read, or when something of the landscape would get lost.
    pub fn all(map: &str, landscape: [u8; 16]) -> Result<Vec<Fragment>, Error> {
        let folders = Folders::find(map).ok_or(Error::Missing("map"))?;
        read(&folders, map, landscape)
    }
}

/// Is a landscape with what its scene says about it.
struct Landscape<'a> {
    id: [u8; 16],
    /// Is its number among all objects of the map.
    number: usize,
    object: &'a Object,
    renderer: &'a Json,
    /// Has the number of its surface next to it.
    collider: Option<(&'a Json, i64)>,
}

impl Landscape<'_> {
    /// Returns a piece from the part with this number, and gives all of its copies this name.
    fn fragment(
        &self,
        call: usize,
        raw: &Raw,
        name: &str,
        copies: &Copies,
    ) -> Result<Fragment, Error> {
        let first = copies.places.first().and_then(|(_, number)| *number);
        let object = made_up(self.id, (call, first), Owner::Copies);
        let model = format!("lycan/{}.vmdl", id_text(object));
        let with = |component: &Json, id: &[u8; 16]| {
            let mut component = component.clone();
            component["__guid"] = id_text(*id).into();
            component["Model"] = model.as_str().into();
            component
        };
        let mut ids = Vec::with_capacity(copies.places.len());
        let mut children = Vec::with_capacity(copies.places.len());
        for (place, number) in &copies.places {
            let own = Ids::of_piece(self.number, self.object, (call, *number), place);
            let own = own.ok_or(Error::Unknown("landscape"))?;
            let models = own.models.iter().map(|id| with(self.renderer, id));
            let colliders = self.collider.iter().zip(&own.colliders);
            let colliders = colliders.map(|((collider, _), id)| with(collider, id));
            let mut child = json!({
                "__guid": id_text(own.object), "__version": VERSION, "Name": name, "Enabled": true,
                "Components": models.chain(colliders).collect::<Vec<_>>(),
            });
            set_transform(&mut child, &own.local);
            children.push(child);
            ids.push(own.object);
        }
        let json = json!({
            "__guid": id_text(object), "__version": VERSION, "Name": name, "Enabled": true,
            "Flags": NOT_NETWORKED, "NetworkMode": NEVER, "Children": children,
        });
        let surface = self.collider.map(|(_, surface)| surface);
        Ok(Fragment {
            object,
            model: raw.write(&model, &copies.triangles, surface)?,
            name: model,
            json: json.to_string(),
            copies: ids,
        })
    }
}

fn read(folders: &Folders, map: &str, id: [u8; 16]) -> Result<Vec<Fragment>, Error> {
    // Whoever has the whole map knows them already.
    let mut problems = Vec::new();
    let scene = Scene::open(folders, map, &mut problems)?;
    let has_id = |object: &Object| object.ids.as_ref().is_some_and(|ids| ids.object == id);
    let number = scene.objects.iter().position(has_id);
    let number = number.ok_or(Error::Missing("landscape"))?;
    let mut models = scene.models.iter();
    let standing = models.find(|model| model.object == Some(number));
    let standing = standing.ok_or(Error::Missing("model"))?;
    let object = &scene.objects[number];

    let file = folders.open(&standing.model, "model")?;
    let raws = raw::read(&file)?;
    let scene = folders.open(&format!("scenes/{map}.scene"), "scene")?;
    let scene = scene.json()?;
    let described = find(list(&scene["GameObjects"]), id).ok_or(Error::Unknown("landscape"))?;
    let component = |id: &[u8; 16], kind: &str| {
        let component = with_id(list(&described["Components"]), *id)?;
        let has_model = path(&component["Model"]) == Some(&standing.model);
        (component["__type"] == kind && has_model).then_some(component)
    };
    let ids = object.ids.as_ref();
    let renderer = ids.and_then(|ids| component(ids.models.first()?, "Sandbox.ModelRenderer"));
    let collider = match ids.and_then(|ids| ids.colliders.first()) {
        None => None,
        Some(id) => {
            let collider = component(id, "Sandbox.ModelCollider");
            let shown = raws.iter().map(|raw| raw.part.mesh.len()).sum();
            Some((
                collider.ok_or(Error::Unknown("collider"))?,
                surface(&file, shown)?,
            ))
        }
    };
    let landscape = Landscape {
        id,
        number,
        object,
        renderer: renderer.ok_or(Error::Unknown("renderer"))?,
        collider,
    };

    let mut names = Names::default();
    let mut parts = Vec::with_capacity(raws.len());
    for raw in raws {
        let material = standing.material.as_ref().unwrap_or(&raw.part.material);
        let paint = names.material(folders, material, &mut problems);
        let (_, paint) = paint.ok_or(Error::Unknown("material"))?;
        // Pieces only get the same numbers as on the map if they come from the same mesh.
        let mut mesh = raw.part.mesh.clone();
        paint.dress(&mut mesh);
        let name = stem(material).to_owned();
        parts.push((mesh.turned(standing.place), name, raw));
    }
    let parts = parts.par_iter().enumerate();
    let fragments = parts.map(|(call, (mesh, name, raw))| {
        let pieces = take_apart(mesh);
        let fragments = pieces
            .iter()
            .map(|copies| landscape.fragment(call, raw, name, copies));
        fragments.collect::<Result<Vec<_>, _>>()
    });
    let fragments: Vec<_> = fragments.collect::<Result<_, _>>()?;
    Ok(fragments.into_iter().flatten().collect())
}

/// Returns what a scene says about the object with an id, unless that is in a prefab.
fn find(objects: &[Json], id: [u8; 16]) -> Option<&Json> {
    let mut children = objects.iter().map(|object| list(&object["Children"]));
    with_id(objects, id).or_else(|| children.find_map(|children| find(children, id)))
}

/// Returns the object or component with an id.
fn with_id(all: &[Json], id: [u8; 16]) -> Option<&Json> {
    all.iter()
        .find(|one| one["__guid"].as_str().and_then(json::id) == Some(id))
}

/// Returns the surface of a model, if others collide with the triangles that it shows.
fn surface(file: &Resource, shown: usize) -> Result<i64, Error> {
    let data = kv3::read(file.block("PHYS")?)?;
    let find = || {
        let [part] = kv3::list(&data, "m_parts") else {
            return None;
        };
        let forms = part.get("m_rnShape")?;
        let [mesh] = kv3::list(forms, "m_meshes") else {
            return None;
        };
        let others = ["m_spheres", "m_capsules", "m_hulls"];
        let is_only = others.iter().all(|name| kv3::list(forms, name).is_empty());
        let form = mesh.get("m_Mesh")?;
        let triangles = form.get("m_Triangles")?.as_blob()?;
        let is_shown = triangles.len() == shown * size_of::<[u32; 3]>();
        // Triangles can have surfaces of their own, which no landscape of the game does.
        let surfaces = form.get("m_Materials").map(Value::as_array);
        let is_even = surfaces.is_none_or(|all| all.is_some_and(<[_]>::is_empty));
        let number = kv3::number(mesh, "m_nSurfacePropertyIndex").unwrap_or(0);
        let surfaces = kv3::list(&data, "m_surfacePropertyHashes");
        let surface = surfaces.get(number)?.as_i64();
        surface.filter(|_| is_only && is_shown && is_even)
    };
    find().ok_or(Error::Unknown("collision"))
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::{env, fs, process};

    use glam::{Affine3A, Quat, Vec3};

    use super::*;
    use crate::cut::Area;
    use crate::map::Map;
    use crate::mesh::tests::tube;
    use crate::model;
    use crate::model::raw::tests::whole;
    use crate::obstacle::Wire;
    use crate::resource::tests::file;

    /// Checks that these are all pieces that a map has of a landscape, and returns the corners of their triangles.
    fn corners(map: &Map, landscape: usize, fragments: &[Fragment]) -> Vec<Vec3> {
        let ids = map.objects.iter().filter_map(|object| object.ids.as_ref());
        let ids = ids.filter(|ids| ids.landscape == Some(landscape));
        let mut missing: HashMap<_, _> = ids.map(|ids| (ids.object, ids)).collect();
        let known = &map.objects[landscape];
        let place = Affine3A::from_scale_rotation_translation(known.scale, known.turn, known.place);
        let mut corners = Vec::new();
        for fragment in fragments {
            let file = Resource::new(fragment.model.clone()).unwrap();
            let [part] = &model::read(&file).unwrap()[..] else {
                panic!("{} should have one part", fragment.name);
            };
            let mesh = &part.mesh;
            // Others collide with what the model shows.
            let mut wire = Wire::default();
            if !known.ids.as_ref().unwrap().colliders.is_empty() {
                let positions = mesh.corners().positions.iter().copied();
                wire.add_triangles(positions, mesh.triangles().iter().copied());
            }
            assert!(Wire::read(&file).unwrap() == wire, "{}", fragment.name);

            let json: Json = serde_json::from_str(&fragment.json).unwrap();
            let id = |value: &Json| json::id(value["__guid"].as_str().unwrap()).unwrap();
            assert_eq!(id(&json), fragment.object);
            let copies = list(&json["Children"]).iter();
            assert_eq!(copies.clone().map(id).collect::<Vec<_>>(), fragment.copies);
            for copy in copies {
                let ids = missing.remove(&id(copy)).unwrap();
                let components = list(&copy["Components"]).iter();
                let own = [&ids.models[..], &ids.colliders].concat();
                assert_eq!(components.clone().map(id).collect::<Vec<_>>(), own);
                assert!(
                    components
                        .into_iter()
                        .all(|it| it["Model"] == *fragment.name)
                );
                let local = json::transform(copy);
                assert!(local.abs_diff_eq(ids.local, 1e-3), "{local} {}", ids.local);
                let triangles = mesh.triangles().as_flattened().iter();
                let places = triangles.map(|corner| mesh.corners().positions[*corner as usize]);
                corners.extend(places.map(|at| (place * local).transform_point3(at)));
            }
        }
        assert!(missing.is_empty(), "{missing:?}");
        corners
    }

    #[test]
    fn pieces_become_the_objects_of_the_map() {
        let place = |scale: f32, turn: f32, place: Vec3| {
            let turn = Quat::from_rotation_z(turn) * Quat::from_rotation_x(turn);
            Affine3A::from_scale_rotation_translation(Vec3::splat(scale), turn, place)
        };
        let (rock, tree) = (tube(40, 10.0, 4.0), tube(50, 20.0, 1.0));
        let mut merged = rock.turned(place(1.0, 0.0, Vec3::ZERO));
        for (thing, place) in [
            (&rock, place(1.5, 1.0, Vec3::new(3000.0, 0.0, 5.0))),
            (&tree, place(1.0, 2.0, Vec3::new(0.0, 700.0, 0.0))),
            (&tube(3, 1.0, 1.0), place(1.0, 0.0, Vec3::splat(70.0))),
        ] {
            merged.append(&thing.turned(place));
        }

        let folder = env::temp_dir().join(format!("lycan_map-landscape-{}", process::id()));
        fs::create_dir_all(folder.join("scenes")).unwrap();
        let folders = Folders::only(folder.clone());
        let component = |kind: &str, id: &str| {
            let model = json!({ "Path": "ground.vmdl" });
            json!({ "__type": kind, "__guid": id, "Model": model, "Tint": "1,0,0,1" })
        };
        let id = "1a7457dc-bd79-4234-96df-25f8884e8393";
        let renderer = component("Sandbox.ModelRenderer", "2");
        let collider = component("Sandbox.ModelCollider", "3");
        let scene = |components: &[&Json], scale: &str| {
            let ground = json!({
                "__guid": id, "Name": "ground", "Position": "10,20,30", "Rotation": "0,0,0.6,0.8",
                "Scale": scale, "Components": components,
            });
            json!({ "GameObjects": [{ "Name": "World", "Position": "0,0,90", "Children": [ground] }] })
        };
        let read = |scene: &Json, surface: Option<i64>| {
            let scene = file(&[("DATA", scene.to_string().as_bytes())], b"");
            fs::write(folder.join("scenes/pond.scene_c"), scene).unwrap();
            let model = whole(&merged, "rock.vmat", surface);
            fs::write(folder.join("ground.vmdl_c"), model).unwrap();
            read(&folders, "pond", json::id(id).unwrap())
        };

        for (components, surface) in [(&[&renderer][..], None), (&[&renderer, &collider], Some(7))]
        {
            let fragments = read(&scene(components, "2,2,2"), surface).unwrap();
            let map = Map::read(&folders, "pond", 1024).unwrap();
            let copies = fragments.iter().map(|fragment| fragment.copies.len());
            assert_eq!(copies.collect::<Vec<_>>(), [2, 1, 1]);
            let found = corners(&map, 0, &fragments);
            let ground = place(1.0, 0.0, Vec3::new(10.0, 20.0, 120.0));
            let ground = ground * Affine3A::from_quat(Quat::from_xyzw(0.0, 0.0, 0.6, 0.8));
            let ground = ground * Affine3A::from_scale(Vec3::splat(2.0));
            let expected = merged.turned(ground);
            assert_eq!(found.len(), 3 * expected.len());
            for corner in &expected.corners().positions {
                let is_there = |other: &Vec3| other.distance(*corner) < 0.05;
                assert!(found.iter().any(is_there), "{corner}");
            }
            // Everything else stays as it is in the landscape.
            assert!(fragments[0].json.contains(r#""Tint":"1,0,0,1""#));
        }

        // Without a refusal each of these would lose something.
        let mut form = component("Sandbox.BoxCollider", "4");
        (form["Center"], form["Scale"]) = ("0,0,0".into(), "1,1,1".into());
        for (components, scale, surface) in [
            (&[&renderer, &collider][..], "2,2,2", None),
            (&[&renderer, &form], "2,2,2", Some(7)),
            (&[&renderer, &collider, &collider], "2,2,2", Some(7)),
            (&[&renderer], "2,2,1", None),
        ] {
            let fragments = read(&scene(components, scale), surface);
            assert!(fragments.is_err(), "{components:?} {scale}");
        }
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    #[ignore = "needs the files of the game"]
    fn both_landscapes_with_a_collider_can_be_taken_apart() {
        let map = Map::open("puddle_pond", 1024).unwrap().unwrap();
        for name in ["terrain_main", "terrain_main_no_cam"] {
            let mut objects = map.objects.iter();
            let number = objects.position(|object| object.name == name).unwrap();
            let id = map.objects[number].ids.as_ref().unwrap().object;
            let fragments = Fragment::all("puddle_pond", id).unwrap();
            let found = corners(&map, number, &fragments);

            let folders = Folders::find("puddle_pond").unwrap();
            let file = folders
                .open(&format!("models/{name}.vmdl"), "model")
                .unwrap();
            let parts = model::read(&file).unwrap();
            let shown: usize = parts.iter().map(|part| part.mesh.len()).sum();
            assert_eq!(found.len(), 3 * shown);
            let places = parts.iter().flat_map(|part| &part.mesh.corners().positions);
            let (expected, found) = (Area::around(places.copied()), Area::around(found));
            for (a, b) in [(expected.low, found.low), (expected.high, found.high)] {
                assert!(a.distance(b) < 0.1, "{a} is not {b}");
            }
        }
    }

    #[test]
    fn a_model_only_has_a_surface_when_it_looks_like_its_collision() {
        let mesh = tube(4, 1.0, 1.0);
        let model = Resource::new(whole(&mesh, "a.vmat", Some(7))).unwrap();
        assert_eq!(surface(&model, mesh.len()).unwrap(), 7);
        assert!(surface(&model, mesh.len() + 1).is_err());
    }
}
