//! Puts maps into the world, where all copies of a shape are drawn together.

use std::f32::consts::FRAC_PI_2;

use bevy::camera::primitives::{Aabb, MeshAabb};
use bevy::camera::visibility::{NoCpuCulling, RenderLayers, VisibilityRange};
use bevy::ecs::system::SystemParam;
use bevy::light::NotShadowCaster;
use bevy::math::{Affine3A, Vec3A};
use bevy::picking::mesh_picking::ray_cast::{MeshRayCast, MeshRayCastSettings, RayCastVisibility};
use bevy::prelude::*;
use bevy_hanabi::EffectAsset;
use lycan_map::{Dewdrop, Keeper, Kind, Light, Material, Soil, Weather};
use lycan_recording::METERS;

use super::dew::Drop;
use super::heights::Heights;
use super::light::{Leafy, SUN};
use super::materials::face::Face;
use super::materials::glass::Glass;
use super::materials::ground::Painted;
use super::materials::surface::Surface;
use super::materials::water::Water;
use super::materials::wings::Wings;
use super::objects::{Objects, Part};
use super::particles::rain;
use super::probes;
use super::ready::{Ground, Ready, Shape, Standing};
use super::repaint::Repaint;
use super::sprites::clouds::{self, Cover};
use super::{MAP_LAYER, Scenery};

/// Is how many frames after a map or clothes came the picture may still miss something.
pub(super) const FRESH: u32 = 3;

/// Is the map that is shown.
#[derive(Debug, Default, Resource)]
pub struct Land {
    /// Is a map that is not in the world yet.
    pub(super) next: Option<Box<Ready>>,
    /// Has all pictures of the map, and those that replace them with the next update.
    images: Vec<Handle<Image>>,
    repaint: Option<Repaint>,
    /// Has all entities of the map.
    pub(super) root: Option<Entity>,
    /// Has those that would only be in the way of a camera that looks at the map from outside.
    pub(super) outside: Option<Entity>,
    /// Is where one can walk in meters.
    low: Vec3,
    high: Vec3,
    /// Counts what the picture of the map depends on, and is 0 without a map.
    version: u32,
    /// Is how many more frames it counts up, because not everything arrives at once.
    fresh: u32,
    pub(super) light: Light,
    pub(super) sky: Option<Handle<Image>>,
    pub(super) dandelions: Vec<Affine3A>,
    pub(super) keepers: Vec<Keeper>,
    pub(super) weather: Option<Weather>,
    /// Is missing without a map.
    pub(super) heights: Option<Heights>,
    /// Is missing without any painted ground.
    soil: Option<Soil>,
}

impl Land {
    /// Puts a map into the world with the next update.
    pub fn show(&mut self, ready: Box<Ready>) {
        self.next = Some(ready);
    }

    /// Replaces the textures of the map with the next update.
    pub fn repaint(&mut self, repaint: Repaint) {
        self.repaint = Some(repaint);
    }

    /// Returns new pictures once, with those that they replace.
    pub(super) fn repainted(&mut self) -> Option<(Repaint, &[Handle<Image>])> {
        Some((self.repaint.take()?, &self.images))
    }

    /// Removes the map from the world.
    pub fn clear(&mut self, commands: &mut Commands) {
        if let Some(root) = self.root {
            commands.entity(root).despawn();
        }
        *self = Land::default();
    }

    /// Returns where the sun is, which lights people and voxels as well.
    pub fn sun(&self) -> Vec3 {
        let sun = self.light.sun.map(|sun| vec3(sun.x, sun.z, -sun.y));
        sun.unwrap_or(SUN).normalize()
    }

    /// Returns the exposure, the brightness and the saturation, which are no part of the light.
    pub fn film(&self) -> Vec3 {
        vec3(
            self.light.exposure,
            self.light.brightness,
            self.light.saturation,
        )
    }

    /// Returns how much of their own colors marked pixels keep in the end, and the exposure of those.
    pub fn own(&self) -> Vec2 {
        let light = &self.light;
        let exposure = light.exposure.lerp(1.0, light.exposure_exemption);
        vec2(light.exemption, exposure)
    }

    /// Returns the weather of the map, if it can have any.
    pub fn weather(&self) -> Option<&Weather> {
        self.weather.as_ref()
    }

    /// Returns the places where dandelions grow, in inches with z up.
    pub fn dandelions(&self) -> &[Affine3A] {
        &self.dandelions
    }

    /// Returns the shopkeepers, whom the map does not draw.
    pub fn keepers(&self) -> &[Keeper] {
        &self.keepers
    }

    /// Returns whether there is a map, which may also be hidden.
    pub fn is_there(&self) -> bool {
        self.root.is_some()
    }

    /// Returns the height of the water at a place in meters, unless there is none or something else is above it.
    pub fn water(&self, place: Vec3) -> Option<f32> {
        let ground = vec2(place.x, -place.z) / METERS;
        Some(self.heights.as_ref()?.water(ground)? * METERS)
    }

    /// Returns where someone at a place leaves prints, and the direction of the ground, in inches with z up.
    ///
    /// The place is in meters, and has to be on sand or mud instead of something that lies on it.
    pub fn print(&self, place: Vec3) -> Option<[Vec3; 2]> {
        /// Is how far from the ground someone still stands on it.
        const NEAR: f32 = 4.0;
        let place = vec3(place.x, -place.z, place.y) / METERS;
        let found = self.soil.as_ref()?.print(place)?;
        ((found[0].z - place.z).abs() < NEAR).then_some(found)
    }

    /// Tells everything that depends on the looks of the map that they changed.
    pub(super) fn refresh(&mut self) {
        self.fresh = FRESH;
    }

    /// Returns whether a place is where one can walk.
    pub(super) fn contains(&self, place: Vec3) -> bool {
        place.cmpge(self.low).all() && place.cmple(self.high).all()
    }

    /// Returns a number that changes whenever the map looks different, and is 0 without a map.
    pub(super) fn version(&self, scenery: Scenery) -> u32 {
        // A hidden map still has characters, and looks different with and without its trees.
        match scenery {
            Scenery::Hidden => (self.version * 3).saturating_sub(2),
            Scenery::Cut => (self.version * 3).saturating_sub(1),
            Scenery::Whole => self.version * 3,
        }
    }
}

/// Finds places on the map that is shown.
#[derive(SystemParam)]
#[expect(missing_debug_implementations, reason = "its queries have none")]
pub struct Terrain<'w, 's> {
    caster: MeshRayCast<'w, 's>,
    parts: Query<'w, 's, &'static Part>,
}

impl Terrain<'_, '_> {
    /// Returns how far away the map is along a ray.
    pub fn hit(&mut self, ray: Ray3d) -> Option<f32> {
        Some(self.first(ray)?.0)
    }

    /// Returns the number of the first object along a ray, unless the ground is in front of it.
    pub fn object(&mut self, ray: Ray3d) -> Option<usize> {
        self.first(ray)?.1
    }

    /// Returns how far away the first part along a ray is, and its object.
    fn first(&mut self, ray: Ray3d) -> Option<(f32, Option<usize>)> {
        let parts = &self.parts;
        let is_part = |entity| parts.contains(entity);
        let how = MeshRayCastSettings::default()
            .with_filter(&is_part)
            .with_visibility(RayCastVisibility::Visible);
        let (part, hit) = self.caster.cast_ray(ray, &how).first()?;
        Some((hit.distance, parts.get(*part).ok()?.object))
    }
}

/// Has everything that copies share.
#[derive(SystemParam)]
pub(super) struct Stock<'w> {
    pub(super) images: ResMut<'w, Assets<Image>>,
    pub(super) meshes: ResMut<'w, Assets<Mesh>>,
    surfaces: ResMut<'w, Assets<Surface>>,
    waters: ResMut<'w, Assets<Water>>,
    glasses: ResMut<'w, Assets<Glass>>,
    faces: ResMut<'w, Assets<Face>>,
    wings: ResMut<'w, Assets<Wings>>,
    grounds: ResMut<'w, Assets<Painted>>,
    covers: ResMut<'w, Assets<Cover>>,
    effects: ResMut<'w, Assets<EffectAsset>>,
}

/// Is what a shape is covered with.
#[derive(Clone, Debug)]
pub(super) enum Coat {
    Surface {
        material: MeshMaterial3d<Surface>,
        /// Is how far the wind can move it in inches.
        sway: f32,
        casts_shadow: bool,
        is_plant: bool,
    },
    Water(MeshMaterial3d<Water>),
    Glass(MeshMaterial3d<Glass>),
    Face(MeshMaterial3d<Face>),
    Wings(MeshMaterial3d<Wings>),
}

/// Is a shape whose meshes Bevy has already.
struct Model {
    /// Has the mesh for each distance, and from how many inches on it is used.
    forms: Vec<(Mesh3d, f32)>,
    space: Aabb,
    /// Is the number of its material.
    material: usize,
}

impl Model {
    /// Returns places around which a box for the model fits.
    ///
    /// Meshes that are there once are already turned, so the box of their object stands in another direction.
    /// The corners of their box would make it far too large.
    fn ends(&self, meshes: &Assets<Mesh>, is_away: bool) -> Vec<Vec3> {
        let mesh = self.forms.first().filter(|_| is_away);
        let mesh = mesh.and_then(|(mesh, _)| meshes.get(mesh));
        let places = mesh.and_then(|mesh| mesh.attribute(Mesh::ATTRIBUTE_POSITION));
        match places.and_then(|places| places.as_float3()) {
            Some(places) => places.iter().copied().map(Vec3::from).collect(),
            None => corners(&self.space).to_vec(),
        }
    }
}

/// Puts a map into the world that was prepared meanwhile.
pub(super) fn place(
    mut commands: Commands,
    mut land: ResMut<Land>,
    mut objects: ResMut<Objects>,
    mut stock: Stock,
) {
    let land = land.bypass_change_detection();
    if land.fresh > 0 {
        (land.fresh, land.version) = (land.fresh - 1, land.version + 1);
    }
    let Some(ready) = land.next.take() else {
        return;
    };
    let turn = Quat::from_rotation_x(-FRAC_PI_2);
    let place = Transform::from_rotation(turn).with_scale(Vec3::splat(METERS));
    let root = commands.spawn((place, Visibility::default())).id();
    let outside = commands
        .spawn((Transform::default(), Visibility::Hidden, ChildOf(root)))
        .id();

    let images = ready.images.into_iter();
    let images: Vec<_> = images.map(|image| stock.images.add(image)).collect();
    let materials = ready.materials.iter();
    let coats: Vec<_> = materials
        .map(|material| stock.coat(material, &images))
        .collect();
    let shapes = ready.shapes.into_iter();
    let models: Vec<_> = shapes.map(|shape| stock.model(shape)).collect();
    *objects = Objects::new(ready.objects);
    for copy in &ready.copies {
        let known = copy.object.and_then(|object| objects.get(object));
        if let Some((object, known)) = copy.object.zip(known) {
            let away = known.known.turn.angle_between(copy.place.rotation);
            let ends = models[copy.shape].ends(&stock.meshes, away > 1e-3);
            objects.cover(object, &copy.place, &ends);
        }
    }
    objects.enclose_obstacles();
    spawn_copies(&mut commands, ready.copies, &models, &coats, |copy| {
        if copy.is_outside { outside } else { root }
    });
    let mut soil = None;
    if let Some(mut ground) = ready.ground {
        soil = ground.soil.take();
        spawn_ground(&mut commands, ground, &mut stock, &images, root);
    }
    for (rank, probe) in ready.probes.iter().enumerate() {
        commands.spawn((probes::reflect(rank, probe, &images), ChildOf(root)));
    }
    if let Some(weather) = &ready.weather {
        spawn_dew(&mut commands, &weather.dew, &models, &coats, root);
        spawn_weather(
            &mut commands,
            weather,
            &ready.heights,
            &mut stock,
            &images,
            root,
        );
    }
    *land = Land {
        next: None,
        repaint: None,
        soil,
        root: Some(root),
        outside: Some(outside),
        low: ready.low,
        high: ready.high,
        version: 1,
        fresh: FRESH,
        light: ready.light,
        sky: ready.sky.map(|sky| images[sky].clone()),
        dandelions: ready.dandelions,
        keepers: ready.keepers,
        weather: ready.weather,
        heights: Some(ready.heights),
        images,
    };
}

impl Stock<'_> {
    /// Lets Bevy prepare all materials again, because they keep the pictures that they had.
    pub(super) fn renew(&mut self) {
        self.surfaces.iter_mut().for_each(|_| ());
        self.waters.iter_mut().for_each(|_| ());
        self.glasses.iter_mut().for_each(|_| ());
        self.faces.iter_mut().for_each(|_| ());
        self.wings.iter_mut().for_each(|_| ());
        self.grounds.iter_mut().for_each(|_| ());
        self.covers.iter_mut().for_each(|_| ());
    }

    /// Adds the material with the textures that belong to it.
    pub(super) fn coat(&mut self, material: &Material, images: &[Handle<Image>]) -> Coat {
        if let Kind::Water(water) = &material.kind {
            let water = self.waters.add(Water::new(water, images));
            return Coat::Water(MeshMaterial3d(water));
        }
        if let Kind::Glass(glass) = material.kind {
            let glass = self.glasses.add(Glass::new(material, glass, images));
            return Coat::Glass(MeshMaterial3d(glass));
        }
        if let Kind::Face(face) = &material.kind {
            let face = self.faces.add(Face::new(material, face, images));
            return Coat::Face(MeshMaterial3d(face));
        }
        if let Kind::Wings(wings) = material.kind {
            let wings = self.wings.add(Wings::new(material, wings, images));
            return Coat::Wings(MeshMaterial3d(wings));
        }
        let surface = Surface::new(material, images);
        Coat::Surface {
            sway: surface.sway(),
            material: MeshMaterial3d(self.surfaces.add(surface)),
            casts_shadow: material.casts_shadow,
            is_plant: matches!(material.kind, Kind::Plant(_) | Kind::Fuzz(_)),
        }
    }

    /// Adds the material of a line, whose shader lets it hang down.
    pub(super) fn hanging(&mut self, material: &Material) -> MeshMaterial3d<Surface> {
        MeshMaterial3d(self.surfaces.add(Surface::new(material, &[]).hanging()))
    }

    /// Adds the meshes of a shape.
    fn model(&mut self, shape: Shape) -> Model {
        let space = shape.forms[0].0.get_aabb().unwrap_or_default();
        let forms = shape.forms.into_iter();
        Model {
            space,
            forms: forms
                .map(|(mesh, from)| (Mesh3d(self.meshes.add(mesh)), from))
                .collect(),
            material: shape.material,
        }
    }
}

/// Returns all corners of a box.
fn corners(space: &Aabb) -> [Vec3; 8] {
    std::array::from_fn(|i| {
        let side = |axis: usize| if i >> axis & 1 == 1 { 1.0 } else { -1.0 };
        let sides = vec3(side(0), side(1), side(2));
        Vec3::from(space.center) + Vec3::from(space.half_extents) * sides
    })
}

/// Spawns all copies below the entity that `parent` returns.
fn spawn_copies(
    commands: &mut Commands,
    copies: Vec<Standing>,
    models: &[Model],
    coats: &[Coat],
    parent: impl Fn(&Standing) -> Entity,
) {
    let (mut solid, mut lit) = (Vec::new(), Vec::new());
    let (mut wet, mut clear) = (Vec::new(), Vec::new());
    let (mut faces, mut leafy) = (Vec::new(), Vec::new());
    for copy in copies {
        let model = &models[copy.shape];
        let coat = &coats[model.material];
        let mut space = model.space;
        if let Coat::Surface { sway, .. } = coat {
            // Plants also need the space where the wind can move them, or they vanish too early.
            space.half_extents +=
                Vec3A::splat(sway / copy.place.scale.abs().min_element().max(1e-3));
        }
        for (i, (mesh, _)) in model.forms.iter().enumerate() {
            let range = range(&model.forms, i, &space, copy.place.scale);
            let part = (
                mesh.clone(),
                space,
                copy.place,
                Part {
                    object: copy.object,
                    place: copy.place,
                    range: range.clone(),
                },
                range,
                RenderLayers::layer(MAP_LAYER),
                ChildOf(parent(&copy)),
            );
            // The processor looks for water and glass in the view, because the picture behind them takes long to make.
            match coat {
                Coat::Water(water) => wet.push((part, water.clone(), NotShadowCaster)),
                Coat::Glass(glass) => clear.push((part, glass.clone(), NotShadowCaster)),
                Coat::Face(face) => {
                    faces.push((part, face.clone(), NotShadowCaster, NoCpuCulling));
                }
                // Only animals have some, which are no part of a map.
                Coat::Wings(_) => {}
                Coat::Surface {
                    material,
                    casts_shadow: true,
                    is_plant,
                    ..
                } if copy.casts_shadow => match is_plant {
                    true => leafy.push((part, material.clone(), Leafy, NoCpuCulling)),
                    false => solid.push((part, material.clone(), NoCpuCulling)),
                },
                Coat::Surface { material, .. } => {
                    lit.push((part, material.clone(), NotShadowCaster, NoCpuCulling));
                }
            }
        }
    }
    commands.spawn_batch(solid);
    commands.spawn_batch(leafy);
    commands.spawn_batch(lit);
    commands.spawn_batch(wet);
    commands.spawn_batch(clear);
    commands.spawn_batch(faces);
}

/// Spawns the painted ground below `root`.
fn spawn_ground(
    commands: &mut Commands,
    ground: Ground,
    stock: &mut Stock,
    images: &[Handle<Image>],
    root: Entity,
) {
    let cover = stock.images.add(ground.cover);
    let material = Painted::new(
        &ground.layers,
        &ground.prints,
        ground.sharpness,
        cover,
        images,
    );
    let material = MeshMaterial3d(stock.grounds.add(material));
    let tiles = ground.tiles.into_iter().map(|tile| {
        (
            Mesh3d(stock.meshes.add(tile)),
            material.clone(),
            Part::default(),
            NoCpuCulling,
            RenderLayers::layer(MAP_LAYER),
            ChildOf(root),
        )
    });
    commands.spawn_batch(tiles.collect::<Vec<_>>());
}

/// Spawns drops of dew below `root`, which grow later.
fn spawn_dew(
    commands: &mut Commands,
    drops: &[Dewdrop],
    models: &[Model],
    coats: &[Coat],
    root: Entity,
) {
    for (number, dewdrop) in drops.iter().enumerate() {
        let drop = dewdrop.placement;
        let model = &models[drop.shape];
        // The game has no other dew, and shadows are kept while drops change their size.
        let Coat::Glass(glass) = &coats[model.material] else {
            continue;
        };
        commands.spawn((
            model.forms[0].0.clone(),
            glass.clone(),
            model.space,
            Transform::from_translation(drop.place).with_rotation(drop.turn),
            Drop::new(number, dewdrop),
            Visibility::Hidden,
            NotShadowCaster,
            RenderLayers::layer(MAP_LAYER),
            ChildOf(root),
        ));
    }
}

/// Spawns everything else below `root` that the weather can show.
fn spawn_weather(
    commands: &mut Commands,
    weather: &Weather,
    heights: &Heights,
    stock: &mut Stock,
    pictures: &[Handle<Image>],
    root: Entity,
) {
    let Stock {
        images,
        meshes,
        covers,
        effects,
        ..
    } = stock;
    if let Some(clouds) = &weather.clouds {
        commands.spawn(clouds::sky(clouds, pictures, meshes, covers, root));
    }
    if let Some(rain) = &weather.rain {
        commands.spawn(rain::rain(
            rain, heights, pictures, images, meshes, effects, root,
        ));
    }
}

/// Returns between which distances a copy with this scale has one of its forms.
fn range<T>(forms: &[(T, f32)], form: usize, space: &Aabb, scale: Vec3) -> VisibilityRange {
    let scale = scale.abs().max_element();
    let from = |form: usize| match forms.get(form) {
        Some((_, 0.0)) => 0.0,
        // Distances are to the middle, and the nearest corner counts.
        Some((_, from)) => (from + space.half_extents.length()) * scale * METERS,
        None => f32::INFINITY,
    };
    VisibilityRange::abrupt(from(form), from(form + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_copies_with_a_shadow_throw_one() {
        let mut world = World::new();
        let root = world.spawn_empty().id();
        let model = Model {
            space: Aabb::default(),
            forms: vec![(Mesh3d::default(), 0.0)],
            material: 0,
        };
        let coat = |casts_shadow| Coat::Surface {
            material: MeshMaterial3d::default(),
            sway: 0.0,
            casts_shadow,
            is_plant: false,
        };
        let mut throwing = world.query_filtered::<&Part, Without<NotShadowCaster>>();
        for (coat, expected) in [(coat(true), vec![Some(1)]), (coat(false), vec![])] {
            let copies = [false, true].map(|casts_shadow| Standing {
                shape: 0,
                place: Transform::default(),
                object: Some(usize::from(casts_shadow)),
                is_outside: false,
                casts_shadow,
            });
            let models = std::slice::from_ref(&model);
            spawn_copies(
                &mut world.commands(),
                copies.into(),
                models,
                &[coat],
                |_| root,
            );
            world.flush();
            let found = throwing.iter(&world).map(|part| part.object);
            assert_eq!(found.collect::<Vec<_>>(), expected);
            world.entity_mut(root).despawn_related::<Children>();
        }
    }

    #[test]
    fn boxes_fit_meshes_that_were_turned_before() {
        let mut meshes = Assets::<Mesh>::default();
        let turn = Quat::from_rotation_z(0.7);
        let mesh = Cuboid::new(10.0, 1.0, 1.0).mesh().build().rotated_by(turn);
        let model = Model {
            space: mesh.get_aabb().unwrap(),
            forms: vec![(Mesh3d(meshes.add(mesh)), 0.0)],
            material: 0,
        };
        let height = |is_away| {
            let ends = model.ends(&meshes, is_away).into_iter();
            let heights = ends.map(|end| (turn.inverse() * end).y);
            heights.fold(0.0, f32::max)
        };
        assert!((height(true) - 0.5).abs() < 1e-3);
        assert!(height(false) > 2.0);
    }
}
