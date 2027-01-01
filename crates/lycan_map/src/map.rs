//! Reads a whole map.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use glam::{Affine3A, Vec3};
use rayon::prelude::*;

use crate::cut::Area;
use crate::error::Error;
use crate::folders::Folders;
use crate::ground::Ground;
use crate::light::Light;
use crate::material::{self, Kind, Material};
use crate::mesh::Mesh;
use crate::model;
use crate::names::Names;
use crate::object::{Ids, Object, join, stem};
use crate::obstacle::{Form, Obstacle, Wire};
use crate::pieces::{Group, arrange, simpler, thinner};
use crate::probe::Probe;
use crate::scene::{Collider, Collides, Keeper, Scene, Standing};
use crate::shape::{Placement, Shape};
use crate::texture::{self, Content, Layout, Texture};
use crate::weather::{DEW_GROUPS, Dewdrop, Weather};

/// Is how many inches are left over the highest ground, which is enough for a person with a name.
const HEADROOM: f32 = 140.0;

/// Is from how many inches on a model that is there once is no single thing, but a landscape.
///
/// These are 50 m, while the largest thing in Mouse Fishing has 11 and the smallest landscape 87.
const LANDSCAPE: f32 = 2000.0;

/// Has everything that stands on a map and never moves.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Map {
    /// Are all different meshes.
    pub shapes: Vec<Shape>,
    /// Are the places of all shapes.
    pub placements: Vec<Placement>,
    /// Are the objects to which the placements belong.
    ///
    /// Objects whose models are broken or taken apart are there too, but have no placements.
    pub objects: Vec<Object>,
    /// Are the materials of the shapes.
    pub materials: Vec<Material>,
    /// Are the textures of materials, of the ground and of the sky.
    pub textures: Vec<Texture>,
    /// Is the painted ground, if there is one.
    pub ground: Option<Ground>,
    /// Is where one can walk, up to a bit over the highest ground.
    ///
    /// Shapes are cut at its sides, so that each of them is either inside or outside.
    pub area: Area,
    /// Is the light of the map, and what happens to its colors.
    pub light: Light,
    /// Is the number of the texture of the sky, which surrounds everything.
    pub sky: Option<usize>,
    /// Are the pictures that surfaces reflect, from the front to the back.
    pub probes: Vec<Probe>,
    /// Are the places of dandelions, whose tops people can take along.
    pub dandelions: Vec<Affine3A>,
    /// Are all shopkeepers.
    pub keepers: Vec<Keeper>,
    /// Is the weather, if the map has any.
    pub weather: Option<Weather>,
    /// Says what is left out because it is broken or missing.
    pub problems: Vec<String>,
}

impl Map {
    /// Reads the map with this name, or returns nothing when it is not on this computer.
    ///
    /// Its textures have at most this many pixels on a side.
    /// Parts that are broken are left out, and named in [`Map::problems`].
    ///
    /// # Errors
    ///
    /// Fails when the scene of the map can't be read.
    pub fn open(name: &str, most: u32) -> Result<Option<Map>, Error> {
        match Folders::find(name) {
            Some(folders) => Map::read(&folders, name, most).map(Some),
            None => Ok(None),
        }
    }

    pub(crate) fn read(folders: &Folders, name: &str, most: u32) -> Result<Map, Error> {
        let mut map = Map::default();
        let scene = Scene::open(folders, name, &mut map.problems)?;
        let mut names = Names::default();
        if let Some((name, place)) = &scene.ground {
            let mut ground = map.check(name, Ground::open(folders, name, *place));
            if let Some(ground) = &mut ground {
                ground.read_prints(folders, &mut map.problems);
            }
            let mut number = |name: &String, content| Some(names.texture(name, content));
            map.ground = ground.and_then(|ground| ground.with(&mut number));
        }
        map.light = scene.light;
        map.dandelions = scene.dandelions;
        map.keepers = scene.keepers.all().collect();
        if let Some(name) = &scene.sky {
            let sky = map.check(name, material::sky(folders, name));
            map.sky = sky.map(|sky| names.texture(&sky, Content::Colors));
        }
        for probe in Probe::needed(scene.probes) {
            let mut number = |name: &String| Some(names.texture(name, Content::Colors));
            map.probes.push(probe.with(&mut number));
        }
        map.area = area(scene.bounds, map.ground.as_ref());
        map.objects = scene.objects;
        let parts = map.read_models(folders, &scene.models, &mut names);
        let weather = map.check("weather", scene.weather.read(folders)).flatten();
        map.weather =
            weather.map(|weather| weather.with(|name| Some(names.texture(name, Content::Colors))));
        let dew = map.read_models(folders, &scene.dew, &mut names);
        let (materials, textures) = names.into_parts();
        map.materials = materials;
        let landscapes = map.read_colliders(folders, &scene.colliders, &parts);
        map.arrange(parts);
        for landscape in landscapes {
            // Its pieces have them now.
            map.objects[landscape].obstacles.clear();
        }
        map.add_dew(dew);
        map.read_textures(folders, &textures, most);
        Ok(map)
    }

    /// Reads the models of all objects, whose materials get a number.
    fn read_models<'a>(
        &mut self,
        folders: &Folders,
        standing: &'a [Standing],
        names: &mut Names,
    ) -> Vec<Part<'a>> {
        let mut models: BTreeMap<_, Vec<_>> = BTreeMap::new();
        for one in standing {
            // Those with another material are models of their own.
            let model = (one.model.as_str(), one.material.as_deref());
            models.entry(model).or_default().push(one);
        }
        let models: Vec<_> = models.into_iter().collect();
        let read: Vec<Result<Vec<model::Part>, Error>> = models
            .par_iter()
            .map(|((name, _), _)| model::read(&folders.open(name, "model")?))
            .collect();
        let mut parts = Vec::new();
        for (((name, material), places), read) in models.into_iter().zip(read) {
            let read = self.check(name, read).unwrap_or_default();
            let is_landscape = is_landscape(&read, &places);
            for (call, mut part) in read.into_iter().enumerate() {
                let name_of_material = material.unwrap_or(&part.material).to_owned();
                let name_of_material = name_of_material.as_str();
                let paint = names.material(folders, name_of_material, &mut self.problems);
                let Some((material, paint)) = paint else {
                    continue;
                };
                paint.dress(&mut part.mesh);
                parts.push(Part {
                    mesh: part.mesh,
                    landscape: is_landscape.then(|| stem(name_of_material).to_owned()),
                    material: *material,
                    places: places.clone(),
                    call,
                });
            }
        }
        parts
    }

    /// Reads what others collide with, and returns the objects that will be taken apart.
    fn read_colliders(
        &mut self,
        folders: &Folders,
        colliders: &[Collider],
        parts: &[Part],
    ) -> BTreeSet<usize> {
        let landscapes = parts.iter().filter(|part| part.landscape.is_some());
        let landscapes = landscapes.filter_map(|part| part.places.first()?.object);
        let landscapes: BTreeSet<usize> = landscapes.collect();
        let models = colliders
            .iter()
            .filter_map(|collider| match &collider.form {
                Collides::Model(name) if !landscapes.contains(&collider.object) => {
                    Some(name.as_str())
                }
                _ => None,
            });
        let models: BTreeSet<&str> = models.collect();
        let read = |name: &&str| Wire::read(&folders.open(name, "model")?);
        let models: Vec<_> = models.into_iter().collect();
        let read: Vec<_> = models.par_iter().map(read).collect();
        let mut wires = HashMap::new();
        for (name, wire) in models.into_iter().zip(read) {
            if let Some(wire) = self.check(name, wire) {
                wires.insert(name, Arc::new(wire));
            }
        }
        for collider in colliders {
            let form = match &collider.form {
                // The game collides with the same triangles that it shows.
                Collides::Model(_) if landscapes.contains(&collider.object) => Some(Form::Shown),
                Collides::Model(name) => wires.get(name.as_str()).cloned().map(Form::Own),
                Collides::Solid(solid) => Some(Form::Own(Arc::new(Wire::of(solid)))),
            };
            let form = form.filter(|form| match form {
                Form::Own(wire) => !wire.edges.is_empty(),
                Form::Shown => true,
            });
            let is_trigger = collider.is_trigger;
            let obstacle = form.map(|form| Obstacle { form, is_trigger });
            self.objects[collider.object].obstacles.extend(obstacle);
        }
        landscapes
    }

    /// Turns the parts of models into shapes, of which as little as possible has to be drawn.
    fn arrange(&mut self, parts: Vec<Part>) {
        let arranged: Vec<_> = parts
            .into_par_iter()
            .map(|mut part| {
                let mesh = std::mem::take(&mut part.mesh);
                let places: Vec<_> = part.places.iter().map(|one| one.place).collect();
                let groups = arrange(&mesh, &places, &self.area);
                let pieces = match part.landscape {
                    Some(_) => middles(&groups),
                    None => BTreeMap::new(),
                };
                (part, groups, pieces)
            })
            .collect();
        let mut counts = HashMap::new();
        for (part, groups, pieces) in arranged {
            let landscape = part.landscape.as_ref();
            let pieces = landscape.map(|name| self.add_pieces(name, &part, pieces, &mut counts));
            for group in groups {
                self.add(group, part.material, |number| {
                    let whole = match &part.places[..] {
                        // It is made of many pieces.
                        [whole] => Some(whole),
                        places => number.and_then(|number| places.get(number)),
                    };
                    let object = match &pieces {
                        Some(pieces) => pieces.get(&number).copied(),
                        None => whole.and_then(|whole| whole.object),
                    };
                    (object, whole.is_none_or(|whole| whole.casts_shadow))
                });
            }
        }
    }

    /// Adds an object for each piece of a part of a landscape, and returns their numbers.
    ///
    /// The game has no names for them, so `name` is that of their material, and `counts` says how often it was used.
    fn add_pieces(
        &mut self,
        name: &str,
        part: &Part,
        pieces: BTreeMap<Option<usize>, (Vec3, Affine3A)>,
        counts: &mut HashMap<String, usize>,
    ) -> HashMap<Option<usize>, usize> {
        let landscape = part.places.first().and_then(|whole| whole.object);
        let landscape = landscape.map(|number| (number, self.objects[number].clone()));
        let object = landscape.as_ref().map(|(_, object)| object);
        let obstacles = object.map(|object| object.obstacles.clone());
        let obstacles = obstacles.unwrap_or_default();
        let within = object.map(|object| join(&object.within, &object.name));
        let within = within.unwrap_or_default();
        let count = counts.entry(name.to_owned()).or_default();
        let add = |(number, (middle, whole)): (Option<usize>, (Vec3, Affine3A))| {
            let name = match number {
                // The smallest pieces are together.
                None => name.to_owned(),
                Some(_) => {
                    *count += 1;
                    format!("{name} {count}")
                }
            };
            let place = Affine3A::from_translation(middle);
            let ids = landscape.as_ref().and_then(|(landscape, object)| {
                Ids::of_piece(*landscape, object, (part.call, number), &whole)
            });
            self.objects.push(Object {
                obstacles: obstacles.clone(),
                ids,
                ..Object::new(name, within.clone(), place)
            });
            (number, self.objects.len() - 1)
        };
        pieces.into_iter().map(add).collect()
    }

    /// Adds drops, which stay whole because they grow around their places.
    fn add_dew(&mut self, parts: Vec<Part>) {
        let Some(weather) = &mut self.weather else {
            return;
        };
        for part in parts {
            let shape = self.shapes.len();
            let corners = &part.mesh.corners().positions;
            let corners = || corners.iter().copied();
            let low = corners().fold(Vec3::INFINITY, Vec3::min);
            let high = corners().fold(Vec3::NEG_INFINITY, Vec3::max);
            for Standing { place: whole, .. } in part.places {
                let (scale, turn, place) = whole.to_scale_rotation_translation();
                weather.dew.push(Dewdrop {
                    placement: Placement {
                        shape,
                        place,
                        turn,
                        scale,
                        object: None,
                        is_outside: false,
                        casts_shadow: false,
                    },
                    // Neighbors have numbers that are close, but should not grow together.
                    group: weather.dew.len() * 7 % DEW_GROUPS,
                    middle: whole.transform_point3(low.midpoint(high)),
                    reach: (high.x - low.x) / 2.0 * scale.x + TOUCH,
                });
            }
            self.shapes.push(Shape {
                mesh: part.mesh,
                material: part.material,
                far: Vec::new(),
            });
        }
    }

    /// Adds a shape with its places, where `belongs` is that of [`Group::placements`].
    fn add(
        &mut self,
        group: Group,
        material: usize,
        belongs: impl Fn(Option<usize>) -> (Option<usize>, bool),
    ) {
        let placements = group.placements(self.shapes.len(), belongs);
        self.placements.extend(placements);
        let mesh = group.mesh;
        let far = match self.materials[material].kind {
            Kind::Fuzz(_) => thinner(&mesh),
            // The wind moves corners by their colors, and light bends at all of these.
            Kind::Plant(_) | Kind::Water(_) | Kind::Glass(_) => Vec::new(),
            _ => simpler(&mesh),
        };
        self.shapes.push(Shape {
            mesh,
            material,
            far,
        });
    }

    /// Returns what was read, or takes a note of why it could not be.
    fn check<T>(&mut self, name: &str, read: Result<T, Error>) -> Option<T> {
        read.map_err(|e| self.problems.push(format!("{name}: {e}")))
            .ok()
    }

    /// Reads all textures, and removes those that are broken from their materials.
    fn read_textures(&mut self, folders: &Folders, names: &[(String, Content)], most: u32) {
        let (textures, numbers) = texture::read_all(folders, names, most, &mut self.problems);
        self.textures = textures;
        let cube = |texture: usize| {
            let texture = numbers[texture]?;
            (self.textures[texture].pixels().layout == Layout::Cube).then_some(texture)
        };
        self.sky = self.sky.and_then(cube);
        let probes = self.probes.iter();
        self.probes = probes
            .map(|probe| probe.with(|picture| cube(*picture)))
            .collect();
        for material in &mut self.materials {
            *material = material.with(&mut |texture, _| numbers[*texture]);
        }
        let weather = self.weather.take();
        self.weather = weather.map(|weather| weather.with(|texture| numbers[*texture]));
        // The ground names its layers by their order, so it needs all of them.
        let ground = self.ground.take();
        self.ground = ground.and_then(|ground| ground.with(&mut |texture, _| numbers[*texture]));
    }
}

/// Returns the part of a map where people can be.
fn area(bounds: Option<[Vec3; 2]>, ground: Option<&Ground>) -> Area {
    let mut area = Area::EVERYWHERE;
    if let Some([low, high]) = bounds {
        area.low = low.with_z(f32::NEG_INFINITY);
        area.high = high.with_z(f32::INFINITY);
    }
    let heights = ground.into_iter().flat_map(Ground::tiles);
    let heights = heights.flat_map(|tile| tile.corners().positions.iter().map(|place| place.z));
    if let Some(top) = heights.max_by(f32::total_cmp) {
        area.high.z = top + HEADROOM;
    }
    area
}

/// Returns whether a model is a part of the map that the game merged from many things.
fn is_landscape(parts: &[model::Part], places: &[&Standing]) -> bool {
    let [whole] = places else {
        return false;
    };
    let corners = parts.iter().flat_map(|part| &part.mesh.corners().positions);
    let area = Area::around(corners.map(|at| whole.place.transform_point3(*at)));
    let size = area.high - area.low;
    size.x.max(size.y) > LANDSCAPE
}

/// Returns the middle of each piece of a mesh that was taken apart, and how it is compared with its first copy.
fn middles(groups: &[Group]) -> BTreeMap<Option<usize>, (Vec3, Affine3A)> {
    let mut areas: BTreeMap<_, (Area, Affine3A)> = BTreeMap::new();
    for group in groups {
        let own = Area::around(group.mesh.corners().positions.iter().copied());
        for place in &group.places {
            // Pieces are turned, so this is only about their middle.
            let ends = [own.low, own.high].map(|end| place.turn.transform_point3(end));
            let known = areas.get(&place.number).into_iter();
            let known = known.flat_map(|(area, _)| [area.low, area.high]);
            let area = Area::around(known.chain(ends));
            areas.insert(place.number, (area, place.whole));
        }
    }
    let middles = areas.into_iter();
    middles
        .map(|(number, (area, whole))| (number, (area.middle(), whole)))
        .collect()
}

/// Is how far from a drop of dew one touches it, in inches.
const TOUCH: f32 = 10.0;

/// Is a part of a model with all places where it stands.
struct Part<'a> {
    mesh: Mesh,
    /// Is the number of its material.
    material: usize,
    places: Vec<&'a Standing>,
    /// Is the name for pieces of it, if they are objects of their own.
    landscape: Option<String>,
    /// Counts the parts of its model, also those that are left out.
    call: usize,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::tests::tube;

    /// Returns two rocks and a leaf, which are so many inches apart.
    fn merged(gap: f32) -> model::Part {
        let mut mesh = Mesh::default();
        for (i, sides) in [40, 3, 50].into_iter().enumerate() {
            let place = Affine3A::from_translation(Vec3::new(gap * i as f32, 0.0, 0.0));
            mesh.append(&tube(sides, 10.0, 4.0).turned(place));
        }
        let material = "materials/rock_set.vmat".to_owned();
        model::Part { mesh, material }
    }

    fn plain() -> Material {
        Material {
            color: [1.0; 4],
            texture: None,
            cutout: None,
            is_two_sided: false,
            casts_shadow: true,
            roughness: 1.0,
            metalness: 0.0,
            bumps: None,
            shade: None,
            sun_shade: 0.0,
            shine_shade: 1.0,
            shine: None,
            brightest: None,
            is_exempt: false,
            kind: Kind::Plain,
        }
    }

    /// Returns something that stands 9000 inches from the next one.
    fn standing(object: usize, casts_shadow: bool) -> Standing {
        Standing {
            model: "pond.vmdl".to_owned(),
            material: None,
            place: Affine3A::from_translation(Vec3::new(0.0, 9e3 * object as f32, 0.0)),
            object: Some(object),
            casts_shadow,
        }
    }

    #[test]
    fn each_copy_says_whether_it_throws_a_shadow() {
        let standing = [(0, true), (1, false)].map(|(object, casts)| standing(object, casts));
        let shadows = |places: &[Standing]| {
            let mut map = Map {
                materials: vec![plain()],
                ..Map::default()
            };
            map.arrange(vec![Part {
                mesh: merged(100.0).mesh,
                material: 0,
                places: places.iter().collect(),
                landscape: None,
                call: 0,
            }]);
            let parts = map.placements.iter();
            let parts = parts.map(|part| (part.object.unwrap(), part.casts_shadow));
            parts.collect::<BTreeSet<_>>()
        };
        assert_eq!(shadows(&standing), BTreeSet::from([(0, true), (1, false)]));
        // What stands alone is taken apart.
        assert_eq!(shadows(&standing[1..]), BTreeSet::from([(1, false)]));
    }

    #[test]
    fn only_pieces_of_landscapes_are_objects() {
        let standing = [0, 1].map(|object| standing(object, true));
        let places = standing.each_ref();
        let [near, far] = [100.0, 3000.0].map(merged);
        assert!(!is_landscape(std::slice::from_ref(&near), &places[..1]));
        assert!(is_landscape(std::slice::from_ref(&far), &places[..1]));
        // Nothing that is there twice was merged.
        assert!(!is_landscape(std::slice::from_ref(&far), &places));

        let place = places[0].place;
        let object = |name: &str| Object::new(name.to_owned(), "World".to_owned(), place);
        let part = |part: &model::Part, place: usize, landscape: Option<&str>| Part {
            mesh: part.mesh.clone(),
            material: 0,
            places: vec![places[place]],
            landscape: landscape.map(str::to_owned),
            call: 0,
        };
        let arranged = |ids: Option<Ids>| {
            let terrain = Object {
                ids,
                ..object("terrain")
            };
            let mut map = Map {
                objects: vec![object("fence"), terrain],
                materials: vec![plain()],
                ..Map::default()
            };
            map.arrange(vec![part(&near, 0, None), part(&far, 1, Some("rock_set"))]);
            map
        };
        let map = arranged(None);
        let pieces = map.objects[2..].iter();
        let pieces: Vec<_> = pieces
            .map(|object| (&*object.name, &*object.within))
            .collect();
        let within = "World/terrain";
        let expected = [
            ("rock_set", within),
            ("rock_set 1", within),
            ("rock_set 2", within),
        ];
        assert_eq!(pieces, expected);
        // Each is where its middle is.
        let mut found: Vec<_> = map.placements.iter().map(|part| part.object).collect();
        found.sort_unstable();
        found.dedup();
        assert_eq!(found, [0, 2, 3, 4].map(Some));
        for part in &map.placements {
            let object = &map.objects[part.object.unwrap()];
            let is_near = object.place.distance(part.place) < 1.0;
            assert!(
                is_near || object.name == "fence",
                "{object:?} is not at {part:?}"
            );
        }

        // Each has ids of its own once the landscape has some, which are the same the next time.
        assert!(map.objects.iter().all(|object| object.ids.is_none()));
        let whole = Ids {
            object: [7; 16],
            local: Affine3A::IDENTITY,
            models: vec![[8; 16]],
            colliders: vec![[9; 16]],
            landscape: None,
        };
        let map = arranged(Some(whole.clone()));
        let ids = map.objects.iter().filter_map(|object| object.ids.as_ref());
        let ids = ids.flat_map(|ids| [ids.object, ids.models[0], ids.colliders[0]]);
        assert_eq!(ids.collect::<BTreeSet<_>>().len(), 4 * 3);
        assert_eq!(arranged(Some(whole)).objects, map.objects);
    }

    #[test]
    #[ignore = "needs the files of the game"]
    fn everything_on_the_map_belongs_to_an_object() {
        let map = Map::open("puddle_pond", 1024).unwrap().unwrap();
        let mut parts = vec![0; map.objects.len()];
        for placement in &map.placements {
            parts[placement.object.unwrap()] += 1;
        }
        let named = |name: &str| map.objects.iter().position(|object| object.name == name);
        assert!(parts[named("bottle").unwrap()] > 0);
        let shown = parts.iter().filter(|parts| **parts > 0).count();
        assert!(shown > 2000);
        let has = |object: &Object, form: fn(&Form) -> bool| {
            object.obstacles.iter().any(|obstacle| form(&obstacle.form))
        };
        assert!(has(
            &map.objects[named("bottle").unwrap()],
            |form| matches!(form, Form::Own(_))
        ));
        let objects = map.objects.iter().zip(&parts);
        // Whoever walks here stands on the rocks themselves.
        let rocks = objects
            .clone()
            .filter(|(object, _)| has(object, |form| *form == Form::Shown));
        assert!(rocks.clone().count() > 500 && rocks.clone().all(|(_, parts)| *parts > 0));
        let hidden = objects.filter(|(object, parts)| **parts == 0 && !object.obstacles.is_empty());
        // These are zones that notice people, invisible walls and seats of swings.
        assert!(hidden.count() > 30);
        let colliders =
            |problem: &&String| problem.contains("collider") || problem.contains("hull");
        assert_eq!(map.problems.iter().find(colliders), None);
        let parents = map.objects.iter().filter_map(|object| object.parent);
        assert!(parents.clone().count() > 0);
        assert!(parents.max().unwrap() < map.objects.len());
    }
}
