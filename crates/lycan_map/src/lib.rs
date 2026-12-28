//! Reads maps of the game from the workshop files that Steam keeps on this computer.
//!
//! [`Map::open`] returns meshes, textures and where they stand, without knowing how to draw them.
//! All places are in inches with z up, like in recordings.

#![forbid(unsafe_code)]

mod cut;
mod folders;
mod ground;
mod kv3;
mod light;
mod material;
mod model;
mod pieces;
mod resource;
mod scene;
mod texture;

use std::collections::HashMap;

use glam::{Quat, Vec3};
use rayon::prelude::*;

pub use crate::cut::Area;
use crate::folders::Folders;
use crate::ground::Heights;
pub use crate::ground::{Ground, Layer};
pub use crate::light::Light;
use crate::material::Paint;
pub use crate::material::water::{Flow, Water};
pub use crate::material::{Bank, BankLayer, Bumps, Fur, Fuzz, Kind, Material, Plant, Varied, Wind};
pub use crate::model::Mesh;
use crate::model::Part;
use crate::pieces::{Group, arrange, thinner};
pub use crate::resource::Error;
use crate::resource::Resource;
use crate::scene::Scene;
pub use crate::texture::{Content, Format, Texture};

/// Is a mesh that can stand in many places.
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    /// Has the triangles around the middle of the shape.
    pub mesh: Mesh,
    /// Is the number of its material.
    pub material: usize,
    /// Are simpler meshes for when it is far away, with the farthest at the end.
    pub far: Vec<Far>,
}

/// Is a simpler mesh that looks the same from far away.
#[derive(Clone, Debug, PartialEq)]
pub struct Far {
    /// Has the triangles around the middle of the shape.
    pub mesh: Mesh,
    /// Is from how many inches on it can be used, for a copy that is not scaled.
    pub from: f32,
}

/// Is how many inches are left over the highest ground, which is enough for a person with a name.
const HEADROOM: f32 = 140.0;

/// Is where a shape stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Copy {
    /// Is the number of the shape.
    pub shape: usize,
    /// Is where the middle of the shape is.
    pub place: Vec3,
    /// Is how the shape is turned.
    pub turn: Quat,
    /// Is how much larger it is on each axis.
    pub scale: Vec3,
    /// Says whether it is outside of [`Map::area`].
    pub is_outside: bool,
}

/// Has everything that stands on a map and never moves.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Map {
    /// Are all different meshes.
    pub shapes: Vec<Shape>,
    /// Are the places of all shapes.
    pub copies: Vec<Copy>,
    /// Are the materials of the shapes.
    pub materials: Vec<Material>,
    /// Are the textures of materials, of the ground and of the sky.
    pub textures: Vec<Texture>,
    /// Is the painted ground, if there is one.
    pub ground: Option<Ground>,
    /// Is where one can walk, up to a bit over the highest ground.
    ///
    /// Shapes are cut at its sides, so that each copy is either inside or outside.
    pub area: Area,
    /// Is the light of the map, and what happens to its colors.
    pub light: Light,
    /// Is the number of the texture of the sky, which surrounds everything.
    pub sky: Option<usize>,
    /// Says what is left out because it is broken or missing.
    pub problems: Vec<String>,
}

impl Map {
    /// Reads the map with this name, or returns nothing when it is not on this computer.
    ///
    /// Parts that are broken are left out, and named in [`Map::problems`].
    ///
    /// # Errors
    ///
    /// Fails when the scene of the map can't be read.
    pub fn open(name: &str) -> Result<Option<Map>, Error> {
        match Folders::find(name) {
            Some(folders) => Map::read(&folders, name).map(Some),
            None => Ok(None),
        }
    }

    fn read(folders: &Folders, name: &str) -> Result<Map, Error> {
        let mut map = Map::default();
        let scene = Scene::open(folders, name, &mut map.problems)?;
        let mut names = Names::default();
        if let Some((name, place)) = &scene.ground {
            let ground = Heights::open(folders, name, *place);
            map.ground = map.check(name, ground).map(|ground| Ground {
                tiles: ground.tiles,
                side: ground.side,
                cover: ground.cover,
                layers: ground
                    .layers
                    .into_iter()
                    .filter_map(|layer| {
                        layer.with(|name, content| Some(names.texture(name, content)))
                    })
                    .collect(),
                sharpness: ground.sharpness,
            });
        }
        map.light = scene.light;
        if let Some(name) = &scene.sky {
            let sky = map.check(name, material::sky(folders, name));
            map.sky = sky.map(|sky| names.texture(sky, Content::Colors));
        }
        map.area = area(scene.bounds, map.ground.as_ref());
        let mut models = HashMap::new();
        for object in &scene.objects {
            // Objects with another material are models of their own.
            let model = (object.model.as_str(), object.material.as_deref());
            models
                .entry(model)
                .or_insert_with(Vec::new)
                .push(object.place);
        }
        let mut models: Vec<_> = models.into_iter().collect();
        models.sort_by_key(|(model, _)| *model);
        let read: Vec<Result<Vec<Part>, Error>> = models
            .par_iter()
            .map(|((name, _), _)| {
                let path = folders.path(name).ok_or(Error::Missing("model"))?;
                model::read(&Resource::open(&path)?)
            })
            .collect();
        let mut jobs = Vec::new();
        for (((name, material), places), parts) in models.into_iter().zip(read) {
            let parts = map.check(name, parts).unwrap_or_default();
            for mut part in parts {
                let material = material.unwrap_or(&part.material);
                let Some((number, paint)) = names.material(folders, material, &mut map) else {
                    continue;
                };
                paint.dress(&mut part.mesh);
                jobs.push((part.mesh, *number, places.clone()));
            }
        }
        let arranged: Vec<_> = jobs
            .into_par_iter()
            .map(|(mesh, material, places)| (arrange(&mesh, &places, &map.area), material))
            .collect();
        for (groups, material) in arranged {
            for group in groups {
                map.add(group, material);
            }
        }
        map.read_textures(folders, &names.textures);
        Ok(map)
    }

    fn add(&mut self, group: Group, material: usize) {
        let shape = self.shapes.len();
        let mesh = group.mesh;
        let far = match self.materials[material].kind {
            Kind::Fuzz(_) => thinner(&mesh),
            _ => Vec::new(),
        };
        self.shapes.push(Shape {
            mesh,
            material,
            far,
        });
        self.copies.extend(group.places.iter().map(|at| {
            let (scale, turn, place) = at.turn.to_scale_rotation_translation();
            Copy {
                shape,
                place,
                turn,
                scale,
                is_outside: at.is_outside,
            }
        }));
    }

    /// Returns what was read, or takes a note of why it could not be.
    fn check<T>(&mut self, name: &str, read: Result<T, Error>) -> Option<T> {
        read.map_err(|e| self.problems.push(format!("{name}: {e}")))
            .ok()
    }

    /// Reads all textures, and removes those that are broken from their materials.
    fn read_textures(&mut self, folders: &Folders, names: &[(String, Content)]) {
        let read: Vec<_> = names
            .par_iter()
            .map(|(name, content)| {
                let path = folders.path(name).ok_or(Error::Missing("texture"))?;
                texture::read(&Resource::open(&path)?, *content)
            })
            .collect();
        let mut numbers = Vec::with_capacity(names.len());
        for ((name, _), texture) in names.iter().zip(read) {
            let texture = self.check(name, texture);
            numbers.push(texture.map(|texture| {
                self.textures.push(texture);
                self.textures.len() - 1
            }));
        }
        let sky = self.sky.and_then(|sky| numbers[sky]);
        self.sky = sky.filter(|sky| self.textures[*sky].is_cube);
        for material in &mut self.materials {
            *material = material.with(&mut |texture, _| numbers[*texture]);
        }
        // The ground names its layers by their order, so it needs all of them.
        self.ground.take_if(|ground| {
            let layers = ground.layers.iter();
            let layers = layers.map(|layer| layer.with(|texture, _| numbers[texture]));
            let layers: Option<Vec<_>> = layers.collect();
            let is_broken = layers.is_none();
            ground.layers = layers.unwrap_or_default();
            is_broken
        });
    }
}

/// Returns the part of a map where people can be.
fn area(bounds: Option<[Vec3; 2]>, ground: Option<&Ground>) -> Area {
    let mut area = Area::EVERYWHERE;
    if let Some([low, high]) = bounds {
        area.low = low.with_z(f32::NEG_INFINITY);
        area.high = high.with_z(f32::INFINITY);
    }
    let heights = ground.into_iter().flat_map(|ground| &ground.tiles);
    let heights = heights.flat_map(|tile| tile.positions.iter().map(|place| place.z));
    if let Some(top) = heights.max_by(f32::total_cmp) {
        area.high.z = top + HEADROOM;
    }
    area
}

/// Gives each material and texture a number.
#[derive(Debug, Default)]
struct Names {
    /// Has nothing for materials that are left out.
    materials: HashMap<String, Option<(usize, Paint)>>,
    /// Are the names of textures, and what their pixels stand for.
    textures: Vec<(String, Content)>,
}

impl Names {
    fn texture(&mut self, name: String, content: Content) -> usize {
        let texture = (name, content);
        let known = self.textures.iter().position(|known| *known == texture);
        known.unwrap_or_else(|| {
            self.textures.push(texture);
            self.textures.len() - 1
        })
    }

    /// Returns the number of a material and how it changes meshes, unless it can't be shown.
    fn material(
        &mut self,
        folders: &Folders,
        name: &str,
        map: &mut Map,
    ) -> Option<&(usize, Paint)> {
        if !self.materials.contains_key(name) {
            let paint = match Paint::read(folders, name) {
                Err(e) => {
                    map.problems.push(format!("{name}: {e}"));
                    Some(Paint::default())
                }
                Ok(paint) => paint,
            };
            let paint = paint.map(|paint| {
                let mut number = |name: &String, content| Some(self.texture(name.clone(), content));
                map.materials.push(paint.material.with(&mut number));
                (map.materials.len() - 1, paint)
            });
            self.materials.insert(name.to_owned(), paint);
        }
        self.materials.get(name)?.as_ref()
    }
}
