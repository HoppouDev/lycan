//! Shows the map of the game, which has a camera and a picture of its own.
//!
//! `render/layer.rs` keeps the last picture of it, because the map only moves while the window has the
//! focus.

use std::f32::consts::FRAC_PI_2;
use std::iter;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Mutex, PoisonError};
use std::thread;

use bevy::asset::RenderAssetUsages;
use bevy::camera::primitives::{Aabb, MeshAabb};
use bevy::camera::visibility::{NoCpuCulling, RenderLayers, VisibilityRange, VisibilitySystems};
use bevy::camera::{
    CameraProjection, CameraUpdateSystems, Hdr, ImageRenderTarget, RenderTarget, SubCameraView,
};
use bevy::core_pipeline::prepass::DepthPrepass;
use bevy::core_pipeline::tonemapping::{DebandDither, Tonemapping};
use bevy::ecs::system::SystemParam;
use bevy::image::{
    ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor, ToExtents,
};
use bevy::light::cascade::Cascade;
use bevy::light::cluster::ClusterConfig;
use bevy::light::{CascadeShadowConfigBuilder, Cascades, NotShadowCaster, SimulationLightSystems};
use bevy::math::Vec3A;
use bevy::mesh::{Indices, MeshVertexBufferLayoutRef, PrimitiveTopology};
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey, ScreenSpaceTransmission};
use bevy::picking::mesh_picking::ray_cast::{MeshRayCast, MeshRayCastSettings, RayCastVisibility};
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::camera::TemporalJitter;
use bevy::render::extract_component::ExtractComponent;
use bevy::render::occlusion_culling::OcclusionCulling;
use bevy::render::render_resource::{
    AsBindGroup, Extent3d, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError,
    TextureDataOrder, TextureDimension, TextureFormat, TextureUsages, TextureViewDescriptor,
    TextureViewDimension,
};
use bevy::shader::ShaderRef;
use lycan_map::Light;

use crate::camera::{self, SUN};
use crate::recording::Opened;
use crate::render::{Halved, Rest};
use crate::settings::Settings;
use crate::stage::Wake;
use crate::surface::Surface;
use crate::water::{self, Water};
use crate::words::METERS;

/// Keeps the map apart from everything that the other cameras draw.
const MAP_LAYER: usize = 2;
/// Is how many textures the shader of the ground has room for.
const LAYERS: usize = 8;
/// Is how far away the map can be seen in meters, which is much more than its size.
const FAR: f32 = 10_000.0;
/// Is the largest picture for which Bevy can tell what is hidden.
const LARGEST: u32 = 4096;
/// Is how far shadows reach in meters.
const SHADOWS: f32 = 1200.0;
/// Is how far the sharpest shadows reach in meters, which is about as in the game.
const NEAR_SHADOWS: f32 = 30.0;
/// Is how many times shadows get less sharp on the way.
const CASCADES: usize = 3;
/// Is how much nearer to the sun something can be and still throw a shadow, in meters.
///
/// The game has the same limit near the camera, where trees far away would shade the ground otherwise.
const NEAR_CASTERS: f32 = 4096.0 * METERS;
/// Is the same for the least sharp shadows.
const FAR_CASTERS: f32 = 131_072.0 * METERS;
/// Is how many frames after a map came its picture may still miss something.
const FRESH: u32 = 3;

/// Says that a map is there but broken.
const UNREADABLE: &str = "Its files can't be read";

/// Is the material of the painted ground.
#[derive(Asset, AsBindGroup, Clone, Debug, TypePath)]
struct Painted {
    #[uniform(0)]
    paint: Paint,
    #[texture(1, sample_type = "u_int")]
    cover: Handle<Image>,
    #[sampler(2)]
    #[texture(3)]
    color_0: Handle<Image>,
    #[texture(4)]
    color_1: Handle<Image>,
    #[texture(5)]
    color_2: Handle<Image>,
    #[texture(6)]
    color_3: Handle<Image>,
    #[texture(7)]
    color_4: Handle<Image>,
    #[texture(8)]
    color_5: Handle<Image>,
    #[texture(9)]
    color_6: Handle<Image>,
    #[texture(10)]
    color_7: Handle<Image>,
    #[texture(11)]
    bumps_0: Handle<Image>,
    #[texture(12)]
    bumps_1: Handle<Image>,
    #[texture(13)]
    bumps_2: Handle<Image>,
    #[texture(14)]
    bumps_3: Handle<Image>,
    #[texture(15)]
    bumps_4: Handle<Image>,
    #[texture(16)]
    bumps_5: Handle<Image>,
    #[texture(17)]
    bumps_6: Handle<Image>,
    #[texture(18)]
    bumps_7: Handle<Image>,
}

/// Has what the shader needs to know about each layer of the ground.
#[derive(Clone, Copy, Debug, ShaderType)]
struct Paint {
    /// Are how often each layer repeats, how flat its bumps are, and how high.
    layers: [Vec4; LAYERS],
    /// Is how sharply layers meet, or below 0 if they only fade.
    sharpness: f32,
}

impl Material for Painted {
    fn fragment_shader() -> ShaderRef {
        "embedded://lycan_viewer/render/ground.wesl".into()
    }

    fn specialize(
        _: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &MeshVertexBufferLayoutRef,
        _: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        // Shadows end where `reach` says.
        descriptor.primitive.unclipped_depth = false;
        Ok(())
    }
}

/// Adds everything that shows maps.
#[derive(Debug)]
pub(crate) struct MapPlugin;

impl Plugin for MapPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            MaterialPlugin::<Painted>::default(),
            MaterialPlugin::<Water>::default(),
            MaterialPlugin::<Surface>::default(),
        ))
        .init_resource::<Land>()
        .add_systems(Startup, prepare)
        .add_systems(Update, (open, receive).chain())
        // The camera of a new picture only exists after everything else.
        .add_systems(
            PostUpdate,
            aim.before(CameraUpdateSystems)
                .before(camera::rest)
                .before(VisibilitySystems::VisibilityPropagate),
        )
        .add_systems(PostUpdate, shine.before(TransformSystems::Propagate))
        .add_systems(
            PostUpdate,
            reach
                .after(SimulationLightSystems::UpdateDirectionalLightCascades)
                .before(SimulationLightSystems::UpdateLightFrusta),
        )
        .add_systems(PostUpdate, water::flow.after(camera::rest));
    }
}

/// Is the map that is shown.
#[derive(Debug, Default, Resource)]
pub(crate) struct Land {
    /// Is the name of the map, also while it is read or missing.
    name: String,
    /// Is only there while the map is read, and is never locked for long.
    news: Option<Mutex<Receiver<Result<Box<Ready>, &'static str>>>>,
    /// Says why there is no map.
    problem: Option<&'static str>,
    /// Has all entities of the map.
    root: Option<Entity>,
    /// Has those that would only be in the way of a camera that looks at the map from outside.
    outside: Option<Entity>,
    /// Is where one can walk in meters.
    low: Vec3,
    high: Vec3,
    /// Counts what the picture of the map depends on, and is 0 without a map.
    version: u32,
    /// Is how many more frames it counts up, because not everything arrives at once.
    fresh: u32,
    light: Light,
    sky: Option<Handle<Image>>,
}

impl Land {
    /// Returns where the sun is, which lights people and voxels as well.
    pub(crate) fn sun(&self) -> Vec3 {
        let sun = self.light.sun.map(|sun| vec3(sun.x, sun.z, -sun.y));
        sun.unwrap_or(SUN).normalize()
    }

    /// Returns the exposure, the brightness and the saturation, which are no part of the light.
    pub(crate) fn film(&self) -> Vec3 {
        vec3(
            self.light.exposure,
            self.light.brightness,
            self.light.saturation,
        )
    }

    /// Returns whether the map is not there yet.
    pub(crate) fn is_reading(&self) -> bool {
        self.news.is_some()
    }

    /// Returns the map once after it was read, and notes why if there is none.
    fn take(&mut self) -> Option<Box<Ready>> {
        let news = self.news.as_mut()?.get_mut();
        let ready = match news.unwrap_or_else(PoisonError::into_inner).try_recv() {
            Err(TryRecvError::Empty) => return None,
            // The thread ended early, so something is wrong with the files.
            Err(TryRecvError::Disconnected) => Err(UNREADABLE),
            Ok(ready) => ready,
        };
        self.news = None;
        self.problem = ready.as_ref().err().copied();
        ready.ok()
    }

    /// Returns why there is no map, or an empty text.
    pub(crate) fn problem(&self) -> &'static str {
        self.problem.unwrap_or_default()
    }
}

/// Marks each part of the map.
#[derive(Clone, Component, Copy, Debug)]
pub(crate) struct Part;

/// Finds places on the map that is shown.
#[derive(SystemParam)]
pub(crate) struct Terrain<'w, 's> {
    caster: MeshRayCast<'w, 's>,
    parts: Query<'w, 's, (), With<Part>>,
}

impl Terrain<'_, '_> {
    /// Returns how far away the map is along a ray.
    pub(crate) fn hit(&mut self, ray: Ray3d) -> Option<f32> {
        let parts = &self.parts;
        let is_part = |entity| parts.contains(entity);
        let how = MeshRayCastSettings::default()
            .with_filter(&is_part)
            .with_visibility(RayCastVisibility::Visible);
        let (_, hit) = self.caster.cast_ray(ray, &how).first()?;
        Some(hit.distance)
    }
}

/// Marks the sun that only lights the map.
#[derive(Clone, Component, Copy, Debug)]
struct MapSun;

/// Is the camera that draws the map for its parent.
#[derive(Clone, Component, Copy, Debug, Default, ExtractComponent)]
#[extract_app(RenderApp)]
pub(crate) struct MapView {
    /// Is the projection of the parent.
    clip: Mat4,
}

/// Names the camera that draws the map for a view.
#[derive(Clone, Component, Copy, Debug, ExtractComponent)]
#[extract_app(RenderApp)]
pub(crate) struct Backdrop {
    pub(crate) camera: Entity,
    /// Changes whenever the map looks different, and is 0 without one.
    pub(crate) version: u32,
    /// Is the texture of the sky, if it is shown.
    pub(crate) sky: Option<AssetId<Image>>,
}

/// Is a copy of a projection, with which two cameras see exactly the same.
#[derive(Clone, Debug)]
struct Copied(Mat4);

impl CameraProjection for Copied {
    fn get_clip_from_view(&self) -> Mat4 {
        self.0
    }

    fn get_clip_from_view_for_sub(&self, _: &SubCameraView) -> Mat4 {
        self.0
    }

    fn update(&mut self, _: f32, _: f32) {}

    fn far(&self) -> f32 {
        FAR
    }

    fn get_frustum_corners(&self, z_near: f32, z_far: f32) -> [Vec3A; 8] {
        let corner = |x: f32, y: f32, z: f32| {
            let away = self.0.z_axis.w * z + self.0.w_axis.w;
            let at = vec2(x, y) * away - self.0.z_axis.xy() * z - self.0.w_axis.xy();
            Vec3A::new(at.x / self.0.x_axis.x, at.y / self.0.y_axis.y, z)
        };
        let corners =
            |z| [(1.0, -1.0), (1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0)].map(|(x, y)| corner(x, y, z));
        let ([a, b, c, d], [e, f, g, h]) = (corners(z_near), corners(z_far));
        [a, b, c, d, e, f, g, h]
    }
}

/// Is something that stands on the map.
#[derive(Debug)]
struct Shape {
    /// Has the mesh for each distance, and from how many inches on it is used.
    forms: Vec<(Mesh, f32)>,
    /// Is the number of its material.
    material: usize,
}

/// Is a map in the form that Bevy needs, which a thread prepares.
#[derive(Debug)]
struct Ready {
    images: Vec<Image>,
    materials: Vec<lycan_map::Material>,
    shapes: Vec<Shape>,
    /// Has the number of the shape of each copy.
    copies: Vec<(usize, Transform, bool)>,
    ground: Option<Ground>,
    low: Vec3,
    high: Vec3,
    light: Light,
    /// Is the number of the texture of the sky.
    sky: Option<usize>,
}

#[derive(Debug)]
struct Ground {
    tiles: Vec<Mesh>,
    cover: Image,
    layers: [lycan_map::Layer; LAYERS],
    paint: Paint,
}

/// Creates the light for the map, which no figure gets.
fn prepare(mut commands: Commands) {
    commands.spawn((
        MapSun,
        DirectionalLight {
            shadow_maps_enabled: true,
            ..default()
        },
        CascadeShadowConfigBuilder {
            num_cascades: CASCADES,
            first_cascade_far_bound: NEAR_SHADOWS,
            maximum_distance: SHADOWS,
            ..default()
        }
        .build(),
        Transform::from_translation(SUN).looking_at(Vec3::ZERO, Vec3::Y),
        RenderLayers::layer(MAP_LAYER),
    ));
}

/// Adds a camera for the map to one that draws everything else.
///
/// `order` has to be lower than that of the other one.
pub(crate) fn add_camera(
    commands: &mut Commands,
    images: &mut Assets<Image>,
    view: Entity,
    order: isize,
) {
    // Nobody looks at this picture, because the pass for voxels takes what comes before it.
    // Bevy would draw nothing without it.
    let picture = images.add(empty_picture(UVec2::ONE));
    let camera = commands
        .spawn((
            Camera3d {
                depth_texture_usages: (TextureUsages::RENDER_ATTACHMENT
                    | TextureUsages::TEXTURE_BINDING)
                    .into(),
                ..default()
            },
            Camera {
                order,
                is_active: false,
                clear_color: Color::NONE.into(),
                ..default()
            },
            RenderTarget::Image(picture.into()),
            Projection::custom(Copied(Mat4::IDENTITY)),
            MapView::default(),
            (Hdr, Msaa::Off, DepthPrepass, OcclusionCulling),
            // Water needs a picture of everything behind it.
            ScreenSpaceTransmission::default(),
            // The colors have to stay as they are until the voxels are in front of them.
            (Tonemapping::None, DebandDither::Disabled),
            ClusterConfig::Single,
            TemporalJitter::default(),
            AmbientLight::default(),
            RenderLayers::layer(MAP_LAYER),
            ChildOf(view),
        ))
        .id();
    commands.entity(view).insert(Backdrop {
        camera,
        version: 0,
        sky: None,
    });
}

/// Returns a picture without any pixels in memory.
fn empty_picture(size: UVec2) -> Image {
    let mut picture = Image::new_target_texture(size.x, size.y, TextureFormat::R8Unorm, None);
    picture.data = None;
    picture.copy_on_resize = false;
    picture
}

/// Starts to read the map of a recording, unless it is there already.
fn open(
    mut commands: Commands,
    mut land: ResMut<Land>,
    opened: Option<Res<Opened>>,
    wake: Option<Res<Wake>>,
) {
    let Some(opened) = opened.filter(|opened| opened.is_changed()) else {
        return;
    };
    let name = opened.recording.maps().get(opened.map as usize);
    let name = name.map_or("", String::as_str);
    if land.name == name {
        return;
    }
    if let Some(root) = land.root {
        commands.entity(root).despawn();
    }
    let (sender, news) = mpsc::channel();
    *land = Land {
        name: name.to_owned(),
        news: Some(Mutex::new(news)),
        ..default()
    };
    let (name, wake) = (name.to_owned(), wake.map(|wake| wake.clone()));
    thread::spawn(move || {
        // Nobody waits any more when another map was opened meanwhile.
        let _ = sender.send(read(&name).map(Box::new));
        if let Some(Wake(wake)) = wake {
            wake();
        }
    });
}

/// Reads a map, or returns why there is none.
fn read(name: &str) -> Result<Ready, &'static str> {
    match lycan_map::Map::open(name) {
        Ok(Some(map)) => {
            for problem in &map.problems {
                warn!("A part of the map {name} is missing: {problem}");
            }
            Ok(Ready::new(map))
        }
        Ok(None) => Err("Its files are not on this computer"),
        Err(e) => {
            warn!("Can't read the map {name}: {e}");
            Err(UNREADABLE)
        }
    }
}

/// Puts a map into the world that was read meanwhile.
fn receive(
    mut commands: Commands,
    mut land: ResMut<Land>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut surfaces: ResMut<Assets<Surface>>,
    mut painted: ResMut<Assets<Painted>>,
    mut waters: ResMut<Assets<Water>>,
) {
    let land = land.bypass_change_detection();
    if land.fresh > 0 {
        (land.fresh, land.version) = (land.fresh - 1, land.version + 1);
    }
    let Some(ready) = land.take() else {
        return;
    };
    let turn = Quat::from_rotation_x(-FRAC_PI_2);
    let place = Transform::from_rotation(turn).with_scale(Vec3::splat(METERS));
    let root = commands.spawn((place, Visibility::default())).id();
    let outside = commands
        .spawn((Transform::default(), Visibility::Hidden, ChildOf(root)))
        .id();
    let images_: Vec<_> = (ready.images.into_iter())
        .map(|image| images.add(image))
        .collect();
    let surfaces_: Vec<_> = ready
        .materials
        .iter()
        .map(|material| {
            let surface = Surface::new(material, &images_);
            let sway = surface.sway();
            (MeshMaterial3d(surfaces.add(surface)), sway)
        })
        .collect();
    let waters: Vec<_> = ready
        .materials
        .iter()
        .map(|material| {
            let lycan_map::Kind::Water(water) = &material.kind else {
                return None;
            };
            let water = Water::new(water, &images_);
            Some(MeshMaterial3d(waters.add(water)))
        })
        .collect();
    let shapes: Vec<_> = ready
        .shapes
        .into_iter()
        .map(|Shape { forms, material }| {
            let space = forms[0].0.get_aabb().unwrap_or_default();
            let forms = forms.into_iter();
            let forms: Vec<_> = forms
                .map(|(mesh, from)| (Mesh3d(meshes.add(mesh)), from))
                .collect();
            (forms, space, material)
        })
        .collect();
    let (mut solid, mut lit, mut wet) = (Vec::new(), Vec::new(), Vec::new());
    for (shape, place, is_outside) in ready.copies {
        let (forms, mut space, material) = shapes[shape].clone();
        // Plants also need the space where the wind can move them, or they vanish too early.
        let (surface, sway) = &surfaces_[material];
        space.half_extents += Vec3A::splat(sway / place.scale.abs().min_element().max(1e-3));
        for (i, (mesh, _)) in forms.iter().enumerate() {
            let part = (
                mesh.clone(),
                space,
                place,
                Part,
                range(&forms, i, &space, place.scale),
                NoCpuCulling,
                RenderLayers::layer(MAP_LAYER),
                ChildOf(if is_outside { outside } else { root }),
            );
            match &waters[material] {
                Some(water) => wet.push((part, water.clone(), NotShadowCaster)),
                None if ready.materials[material].casts_shadow => {
                    solid.push((part, surface.clone()));
                }
                None => lit.push((part, surface.clone(), NotShadowCaster)),
            }
        }
    }
    commands.spawn_batch(solid);
    commands.spawn_batch(lit);
    commands.spawn_batch(wet);
    if let Some(ground) = ready.ground {
        let cover = images.add(ground.cover.clone());
        let material = MeshMaterial3d(painted.add(ground.material(cover, &images_)));
        let tiles: Vec<_> = ground
            .tiles
            .into_iter()
            .map(|tile| {
                (
                    Mesh3d(meshes.add(tile)),
                    material.clone(),
                    Part,
                    NoCpuCulling,
                    RenderLayers::layer(MAP_LAYER),
                    ChildOf(root),
                )
            })
            .collect();
        commands.spawn_batch(tiles);
    }
    (land.low, land.high) = (ready.low, ready.high);
    land.light = ready.light;
    land.sky = ready.sky.map(|sky| images_[sky].clone());
    (land.root, land.outside) = (Some(root), Some(outside));
    (land.version, land.fresh) = (1, FRESH);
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

/// Turns all lights to where the sun of the map is, and gives the map the colors of its light.
fn shine(
    land: Res<Land>,
    mut lights: Query<&mut Transform, With<DirectionalLight>>,
    mut suns: Query<&mut DirectionalLight, With<MapSun>>,
    mut skies: Query<&mut AmbientLight, With<MapView>>,
) {
    let place = Transform::from_translation(land.sun()).looking_at(Vec3::ZERO, Vec3::Y);
    for mut light in &mut lights {
        light.set_if_neq(place);
    }
    // The shaders of the map take these colors as they are, and not as an amount of light.
    let [sun, sky] = [land.light.sun_color, land.light.sky_color]
        .map(|color| Color::LinearRgba(LinearRgba::from_f32_array_no_alpha(color)));
    for mut light in &mut suns {
        if light.color != sun {
            (light.color, light.illuminance) = (sun, 1.0);
        }
    }
    for mut light in &mut skies {
        if light.color != sky {
            (light.color, light.brightness) = (sky, 1.0);
        }
    }
}

/// Sets how near to the sun something can throw shadows, which Bevy does not limit.
fn reach(mut suns: Query<&mut Cascades, With<MapSun>>) {
    for mut cascades in &mut suns {
        for cascades in cascades.cascades.values_mut() {
            for (i, cascade) in cascades.iter_mut().enumerate() {
                let more = match i + 1 < CASCADES {
                    true => NEAR_CASTERS,
                    false => FAR_CASTERS,
                };
                *cascade = deeper(cascade, more);
            }
        }
    }
}

/// Returns a part of the shadows that begins this much nearer to the sun, and ends at the same place.
fn deeper(cascade: &Cascade, more: f32) -> Cascade {
    let mut clip_from_cascade = cascade.clip_from_cascade;
    // The depth is 0 at the far end and 1 at the near one, which was at a height of 0.
    let depth = 1.0 / clip_from_cascade.z_axis.z;
    clip_from_cascade.z_axis.z = 1.0 / (depth + more);
    clip_from_cascade.w_axis.z = depth / (depth + more);
    Cascade {
        clip_from_cascade,
        clip_from_world: clip_from_cascade * cascade.world_from_cascade.inverse(),
        ..cascade.clone()
    }
}

/// Lets each camera for the map see the same as its parent.
fn aim(
    land: Res<Land>,
    settings: Res<Settings>,
    mut images: ResMut<Assets<Image>>,
    mut views: Query<(
        &Camera,
        &Projection,
        &Transform,
        &RenderTarget,
        Option<&mut Halved>,
        &mut Backdrop,
    )>,
    mut cameras: Query<
        (
            Entity,
            &ChildOf,
            &mut MapView,
            &mut Projection,
            &RenderTarget,
            Has<OcclusionCulling>,
        ),
        Without<Backdrop>,
    >,
    mut visibilities: Query<&mut Visibility>,
    mut commands: Commands,
) {
    let mut show = |entity: Option<Entity>, is_shown| {
        if let Some(mut shown) = entity.and_then(|entity| visibilities.get_mut(entity).ok()) {
            shown.set_if_neq(match is_shown {
                true => Visibility::Inherited,
                false => Visibility::Hidden,
            });
        }
    };
    // The mouse finds no hidden map either.
    show(land.root, settings.has_map);
    // The same map looks different with and without its trees.
    let version = match settings.has_map {
        true => land.version * 2 - u32::from(settings.cuts_trees && land.version > 0),
        false => 0,
    };
    for (entity, ChildOf(view), mut map, mut projection, picture, is_culled) in &mut cameras {
        let Ok((camera, seen, place, target, halved, mut backdrop)) = views.get_mut(*view) else {
            continue;
        };
        if backdrop.version != version {
            backdrop.version = version;
        }
        let (RenderTarget::Image(target), RenderTarget::Image(picture)) = (target, picture) else {
            continue;
        };
        let Some(full) = images.get(&target.handle).map(Image::size) else {
            continue;
        };
        let mut seen = seen.clone();
        let logical = full.as_vec2() / target.scale_factor;
        seen.update(logical.x, logical.y);
        let clip = match &camera.sub_camera_view {
            Some(part) => seen.get_clip_from_view_for_sub(part),
            None => seen.get_clip_from_view(),
        };
        let halved = halved.and_then(|mut halved| {
            if halved.now != halved.next {
                halved.now = halved.next;
            }
            halved.now
        });
        let size = halved.unwrap_or(full);
        let is_resized = resize(&mut images, picture, size);
        if is_resized || map.clip != clip {
            map.clip = clip;
            *projection = Projection::custom(Copied(clip));
        }
        let is_large = size.max_element() > LARGEST;
        if is_large && is_culled {
            commands.entity(entity).remove::<OcclusionCulling>();
        }
        // The map from above has no place for a camera to be in.
        let has_perspective = clip.w_axis.w == 0.0;
        let is_inside = has_perspective
            && place.translation.cmpge(land.low).all()
            && place.translation.cmple(land.high).all();
        // A map that is cut open would look odd in front of a sky.
        let has_sky = is_inside || has_perspective && !settings.cuts_trees;
        let sky = land.sky.as_ref().filter(|_| has_sky).map(Handle::id);
        if backdrop.sky != sky {
            backdrop.sky = sky;
        }
        // shortcut: all views share this, until two of them look from different places at once.
        // A camera that rests needs it too when the setting changes.
        if camera.is_active || settings.is_changed() {
            show(land.outside, is_inside || !settings.cuts_trees);
        }
    }
}

/// Gives a picture another size, and returns whether that changed anything.
fn resize(images: &mut Assets<Image>, picture: &ImageRenderTarget, size: UVec2) -> bool {
    if images.get(&picture.handle).map(Image::size) == Some(size) {
        return false;
    }
    if let Some(mut picture) = images.get_mut(&picture.handle) {
        picture.resize(size.to_extents());
    }
    true
}

/// Draws maps only for views that need a new picture of them.
pub(crate) fn rest(
    views: Query<(&Camera, &Rest, &Backdrop), Without<MapView>>,
    mut cameras: Query<(&ChildOf, &mut Camera), With<MapView>>,
) {
    for (ChildOf(view), mut camera) in &mut cameras {
        let is_active = views.get(*view).is_ok_and(|(view, rest, backdrop)| {
            view.is_active && rest.needs_map && backdrop.version > 0
        });
        if camera.is_active != is_active {
            camera.is_active = is_active;
        }
    }
}

impl Ready {
    fn new(map: lycan_map::Map) -> Self {
        let copies = map.copies.iter().map(|copy| {
            let place = Transform {
                translation: Vec3::from_array(copy.place.to_array()),
                rotation: Quat::from_array(copy.turn.to_array()),
                scale: Vec3::from_array(copy.scale.to_array()),
            };
            (copy.shape, place, copy.is_outside)
        });
        // The lowest place becomes the one farthest to the south.
        let [low, high] = [map.area.low, map.area.high];
        Ready {
            materials: map.materials,
            copies: copies.collect(),
            low: vec3(low.x, low.z, -high.y) * METERS,
            high: vec3(high.x, high.z, -low.y) * METERS,
            light: map.light,
            sky: map.sky,
            images: map.textures.into_iter().map(image).collect(),
            shapes: map
                .shapes
                .into_iter()
                .map(|shape| {
                    let far = shape.far.into_iter().map(|far| (mesh(far.mesh), far.from));
                    Shape {
                        forms: iter::once((mesh(shape.mesh), 0.0)).chain(far).collect(),
                        material: shape.material,
                    }
                })
                .collect(),
            ground: map
                .ground
                .filter(|ground| !ground.layers.is_empty())
                .map(Ground::new),
        }
    }
}

impl Ground {
    /// Returns its material with the textures of the map.
    fn material(&self, cover: Handle<Image>, textures: &[Handle<Image>]) -> Painted {
        let color = |i: usize| textures[self.layers[i].colors].clone();
        let bumps = |i: usize| textures[self.layers[i].bumps].clone();
        Painted {
            paint: self.paint,
            cover,
            color_0: color(0),
            color_1: color(1),
            color_2: color(2),
            color_3: color(3),
            color_4: color(4),
            color_5: color(5),
            color_6: color(6),
            color_7: color(7),
            bumps_0: bumps(0),
            bumps_1: bumps(1),
            bumps_2: bumps(2),
            bumps_3: bumps(3),
            bumps_4: bumps(4),
            bumps_5: bumps(5),
            bumps_6: bumps(6),
            bumps_7: bumps(7),
        }
    }

    fn new(ground: lycan_map::Ground) -> Self {
        // shortcut: more textures than the shader knows look like the last one, until a map has them.
        let layer = |i: usize| ground.layers[i.min(ground.layers.len() - 1)];
        let layers = std::array::from_fn(layer);
        let cover = ground.cover.iter().flat_map(|cover| cover.to_le_bytes());
        Ground {
            layers,
            paint: Paint {
                layers: layers.map(|layer| vec4(layer.repeats, layer.flatness, layer.height, 0.0)),
                sharpness: ground.sharpness.unwrap_or(-1.0),
            },
            cover: Image::new(
                UVec2::splat(ground.side).to_extents(),
                TextureDimension::D2,
                cover.collect(),
                TextureFormat::R32Uint,
                RenderAssetUsages::RENDER_WORLD,
            ),
            tiles: ground.tiles.into_iter().map(mesh).collect(),
        }
    }
}

/// Returns a texture for Bevy, which repeats and stays sharp at flat angles.
fn image(texture: lycan_map::Texture) -> Image {
    let [width, height] = texture.size;
    let format = match texture.format {
        lycan_map::Format::Bc1 => TextureFormat::Bc1RgbaUnormSrgb,
        lycan_map::Format::Bc3 => TextureFormat::Bc3RgbaUnormSrgb,
        lycan_map::Format::Bc4 => TextureFormat::Bc4RUnorm,
        lycan_map::Format::Bc6h => TextureFormat::Bc6hRgbUfloat,
        lycan_map::Format::Bc7 => TextureFormat::Bc7RgbaUnormSrgb,
        lycan_map::Format::Rgba8 => TextureFormat::Rgba8UnormSrgb,
    };
    let format = match texture.content {
        lycan_map::Content::Colors => format,
        lycan_map::Content::Numbers => format.remove_srgb_suffix(),
    };
    let size = Extent3d {
        width,
        height,
        depth_or_array_layers: if texture.is_cube { 6 } else { 1 },
    };
    let mut image = Image::new_uninit(
        size,
        TextureDimension::D2,
        format,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.data = Some(texture.data);
    image.data_order = TextureDataOrder::MipMajor;
    image.texture_descriptor.mip_level_count = texture.levels;
    if texture.is_cube {
        image.texture_view_descriptor = Some(TextureViewDescriptor {
            dimension: Some(TextureViewDimension::Cube),
            ..default()
        });
    }
    let repeat = ImageAddressMode::Repeat;
    let linear = ImageFilterMode::Linear;
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: repeat,
        address_mode_v: repeat,
        mag_filter: linear,
        min_filter: linear,
        mipmap_filter: linear,
        anisotropy_clamp: 4,
        ..default()
    });
    image
}

/// Returns a mesh for Bevy.
fn mesh(from: lycan_map::Mesh) -> Mesh {
    let places: Vec<[f32; 3]> = from
        .positions
        .iter()
        .map(|place| place.to_array())
        .collect();
    let normals: Vec<[f32; 3]> = from
        .normals
        .iter()
        .map(|normal| normal.to_array())
        .collect();
    let uvs: Vec<[f32; 2]> = from.uvs.iter().map(|uv| uv.to_array()).collect();
    let indices = match from.positions.len() <= usize::from(u16::MAX) {
        true => Indices::U16(from.indices.iter().map(|index| *index as u16).collect()),
        false => Indices::U32(from.indices),
    };
    let mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, places)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
    .with_inserted_indices(indices);
    if from.colors.is_empty() {
        return mesh;
    }
    let colors: Vec<[f32; 4]> = from.colors.iter().map(|color| color.to_array()).collect();
    mesh.with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn shadows_begin_nearer_to_the_sun_and_end_at_the_same_place() {
        let clip_from_cascade = Mat4::from_cols(
            Vec4::X,
            Vec4::Y,
            vec4(0.0, 0.0, 0.1, 0.0),
            vec4(0.0, 0.0, 1.0, 1.0),
        );
        let cascade = Cascade {
            world_from_cascade: Mat4::from_translation(vec3(0.0, 0.0, 5.0)),
            clip_from_cascade,
            clip_from_world: Mat4::IDENTITY,
            texel_size: 1.0,
        };
        let deeper = deeper(&cascade, 100.0);
        let depth = |z: f32| deeper.clip_from_world.project_point3(Vec3::Z * z).z;
        assert!((depth(105.0) - 1.0).abs() < 1e-5);
        assert!(depth(-5.0).abs() < 1e-5);
    }

    /// Returns something white without a texture.
    fn surface() -> lycan_map::Material {
        lycan_map::Material {
            color: [1.0; 4],
            texture: None,
            cutout: None,
            is_two_sided: false,
            casts_shadow: true,
            is_shiny: false,
            roughness: 1.0,
            metalness: 0.0,
            bumps: None,
            shade: None,
            sun_shade: 0.0,
            brightest: None,
            kind: lycan_map::Kind::Plain,
        }
    }

    /// Returns a round shape with this material.
    fn ball(material: usize) -> Shape {
        Shape {
            forms: vec![(Sphere::new(0.5).mesh().uv(48, 24), 0.0)],
            material,
        }
    }

    impl Land {
        /// Returns a map of round shapes, each with its middle and its size in meters.
        ///
        /// All of them are copies of one shape, and those that are marked are outside.
        pub(crate) fn of(shapes: &[(Vec3, Vec3, bool)]) -> Self {
            // On a map, z is up and north is the other way.
            let copies = shapes.iter().map(|(place, size, is_outside)| {
                let place = vec3(place.x, -place.z, place.y) / METERS;
                let size = vec3(size.x, size.z, size.y) / METERS;
                let place = Transform::from_translation(place).with_scale(size);
                (0, place, *is_outside)
            });
            let ready = Ready {
                images: Vec::new(),
                materials: vec![surface()],
                shapes: vec![ball(0)],
                copies: copies.collect(),
                ground: None,
                low: Vec3::splat(-10.0),
                high: Vec3::splat(10.0),
                light: Light::default(),
                sky: None,
            };
            let (sender, news) = mpsc::channel();
            sender.send(Ok(Box::new(ready))).unwrap();
            Land {
                news: Some(Mutex::new(news)),
                ..default()
            }
        }

        /// Returns a round shape in the middle, with green water high above it or without.
        pub(crate) fn pond(has_water: bool) -> Self {
            let bed = (Vec3::ZERO, Vec3::splat(4.0), false);
            let water = (vec3(0.0, 4.0, 0.0), vec3(20.0, 0.1, 20.0), false);
            Land::of(&[bed, water]).with(|ready| {
                if !has_water {
                    ready.copies.pop();
                    return;
                }
                let image = lycan_map::Texture {
                    content: lycan_map::Content::Numbers,
                    is_cube: false,
                    size: [1, 1],
                    format: lycan_map::Format::Rgba8,
                    levels: 1,
                    // This looks straight up.
                    data: vec![128, 128, 255, 255],
                };
                ready.images.push(super::image(image));
                ready.materials.push(lycan_map::Material {
                    kind: lycan_map::Kind::Water(Box::new(water::tests::green())),
                    ..surface()
                });
                ready.shapes.push(ball(1));
                ready.copies[1].0 = 1;
            })
        }

        /// Returns the same map with another light and with shapes of another color.
        pub(crate) fn lit(self, light: Light, color: [f32; 3]) -> Self {
            self.with(|ready| {
                ready.light = light;
                ready.materials[0].color = Vec3::from_array(color).extend(1.0).to_array();
            })
        }

        /// Returns the same map with shapes that are plants, which get this color in the wind.
        pub(crate) fn windy(self, color: [f32; 3]) -> Self {
            self.with(|ready| {
                let image = lycan_map::Texture {
                    content: lycan_map::Content::Numbers,
                    is_cube: false,
                    size: [1, 1],
                    format: lycan_map::Format::Rgba8,
                    levels: 1,
                    data: vec![255; 4],
                };
                ready.images.push(super::image(image));
                ready.materials[0].kind = lycan_map::Kind::Plant(lycan_map::Plant {
                    bottom: [1.0; 3],
                    bottom_power: 1.0,
                    wind_color: color,
                    texture_weight: 1.0,
                    wind: Some(lycan_map::Wind {
                        noise: 0,
                        mask: 0,
                        direction: [0.0; 2],
                        speed: 1.0,
                        size: 1.0,
                        push: 0.0,
                        flutter_speed: 1.0,
                        flutter_size: 1.0,
                        flutter: 0.0,
                        mask_middle: [0.0; 2],
                        mask_size: 1.0,
                        mask_strength: 0.0,
                        delay: 0.0,
                    }),
                });
            })
        }

        /// Changes a map that nobody took yet.
        fn with(mut self, change: impl FnOnce(&mut Ready)) -> Self {
            let news = self.news.take().unwrap().into_inner().unwrap();
            let mut ready = news.recv().unwrap().unwrap();
            change(&mut ready);
            let (sender, news) = mpsc::channel();
            sender.send(Ok(ready)).unwrap();
            self.news = Some(Mutex::new(news));
            self
        }
    }

    #[test]
    fn a_copied_projection_has_the_same_corners() {
        let from = PerspectiveProjection {
            aspect_ratio: 1.6,
            ..default()
        };
        let copy = Copied(from.get_clip_from_view());
        let [one, other] = [
            from.get_frustum_corners(-1.0, -50.0),
            copy.get_frustum_corners(-1.0, -50.0),
        ];
        for (one, other) in one.into_iter().zip(other) {
            assert!(one.distance(other) < 1e-3, "{one} is not {other}");
        }
    }
}
