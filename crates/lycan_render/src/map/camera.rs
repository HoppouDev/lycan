//! Has the cameras that draw the map and the characters, each of which sees the same as its parent.

use bevy::camera::visibility::RenderLayers;
use bevy::camera::{CameraProjection, Hdr, ImageRenderTarget, RenderTarget, SubCameraView};
use bevy::core_pipeline::prepass::DepthPrepass;
use bevy::core_pipeline::tonemapping::{DebandDither, Tonemapping};
use bevy::image::ToExtents;
use bevy::light::cluster::ClusterConfig;
use bevy::math::Vec3A;
use bevy::pbr::ScreenSpaceTransmission;
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::camera::TemporalJitter;
use bevy::render::extract_component::ExtractComponent;
use bevy::render::occlusion_culling::OcclusionCulling;
use bevy::render::render_resource::{TextureFormat, TextureUsages};

use super::characters::Rig;
use super::haze::Haze;
use super::land::Land;
use super::probes;
use super::{CAST_LAYER, MAP_LAYER, SUNS_LAYER, Scenery};
use crate::rest::{Halved, Rest};

/// Is how far away the map can be seen in meters, which is much more than its size.
const FAR: f32 = 10_000.0;
/// Is the largest picture for which Bevy can tell what is hidden.
const LARGEST: u32 = 4096;

/// Is a camera that draws the map or the characters for its parent, with the light of the map.
#[derive(Clone, Component, Copy, Debug, Default, ExtractComponent)]
#[extract_app(RenderApp)]
pub struct MapView {
    /// Is the projection of the parent.
    clip: Mat4,
    /// Is the texture of the sky, even where only haze has its colors.
    pub(crate) sky: Option<AssetId<Image>>,
}

impl MapView {
    /// Returns whether things look smaller when they are farther away.
    pub(super) fn has_perspective(&self) -> bool {
        self.clip.w_axis.w == 0.0
    }
}

/// Marks the cameras with a [`MapView`] that draw only characters.
#[derive(Clone, Component, Copy, Debug, Default, ExtractComponent)]
#[extract_app(RenderApp)]
pub struct CastView;

/// Names the cameras that draw the map and the characters for a view.
#[derive(Clone, Component, Copy, Debug, ExtractComponent)]
#[extract_app(RenderApp)]
pub struct Backdrop {
    pub(crate) camera: Entity,
    /// Is the camera for the characters.
    pub(crate) cast: Entity,
    /// Changes whenever the map looks different, and is 0 without one.
    pub(crate) version: u32,
    /// Is the texture of the sky, if it is shown.
    pub(crate) sky: Option<AssetId<Image>>,
}

impl Backdrop {
    /// Returns a number that changes whenever the map looks different, and is 0 without one.
    pub fn version(&self) -> u32 {
        self.version
    }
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

/// Adds cameras for the map and the characters to one that draws everything else.
///
/// They get `order` and the one after it, which have to be lower than that of the other one.
pub fn add_camera(commands: &mut Commands, images: &mut Assets<Image>, view: Entity, order: isize) {
    let camera = spawn_camera(commands, images, view, order, MAP_LAYER);
    // Bevy only finds out what is hidden behind others in a picture with everything.
    commands.entity(camera).insert(OcclusionCulling);
    let cast = spawn_camera(commands, images, view, order + 1, CAST_LAYER);
    commands.entity(cast).insert(CastView);
    commands.entity(view).insert(Backdrop {
        camera,
        cast,
        version: 0,
        sky: None,
    });
}

/// Spawns a camera with the light of the map, which draws what is in a layer.
fn spawn_camera(
    commands: &mut Commands,
    images: &mut Assets<Image>,
    view: Entity,
    order: isize,
    layer: usize,
) -> Entity {
    // Nobody looks at this picture, but Bevy would draw nothing without it.
    let picture = images.add(empty_picture(UVec2::ONE));
    commands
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
            (MapView::default(), Haze::default()),
            (Hdr, Msaa::Off, DepthPrepass),
            // Water and glass need a picture of everything behind them.
            ScreenSpaceTransmission::default(),
            // The colors have to stay as they are until the voxels are in front of them.
            (Tonemapping::None, DebandDither::Disabled),
            ClusterConfig::Single,
            TemporalJitter::default(),
            // Shaders stay the same with a picture that reflects nothing, wherever the camera is.
            (
                AmbientLight::default(),
                probes::reflection(probes::BLACK, 1.0),
            ),
            RenderLayers::layer(layer),
            ChildOf(view),
        ))
        .id()
}

/// Returns a picture without any pixels in memory.
fn empty_picture(size: UVec2) -> Image {
    let mut picture = Image::new_target_texture(size.x, size.y, TextureFormat::R8Unorm, None);
    picture.data = None;
    picture.copy_on_resize = false;
    picture
}

/// Lets each camera for the map and the characters see the same as its parent.
pub(super) fn aim(
    land: Res<Land>,
    scenery: Res<Scenery>,
    mut images: ResMut<Assets<Image>>,
    mut views: Query<(
        &Camera,
        &Projection,
        Ref<Transform>,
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
    // The mouse finds no hidden map either.
    let shown = match *scenery {
        Scenery::Hidden => Visibility::Hidden,
        Scenery::Cut | Scenery::Whole => Visibility::Inherited,
    };
    show(&mut visibilities, land.root, shown);
    let version = land.version(*scenery);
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
        let clip = clip_of(camera, seen, full.as_vec2() / target.scale_factor);
        let size = halved.and_then(go_on).unwrap_or(full);
        let is_resized = resize(&mut images, picture, size);
        if is_resized || map.clip != clip {
            map.clip = clip;
            *projection = Projection::custom(Copied(clip));
        }
        if size.max_element() > LARGEST && is_culled {
            commands.entity(entity).remove::<OcclusionCulling>();
        }
        // The map from above has no place for a camera to be in.
        let has_perspective = map.has_perspective();
        let is_inside = has_perspective && land.contains(place.translation);
        // A map that is cut open would look odd in front of a sky.
        let has_sky = is_inside || has_perspective && *scenery != Scenery::Cut;
        let sky = land.sky.as_ref().map(Handle::id);
        if map.sky != sky {
            map.sky = sky;
        }
        let sky = sky.filter(|_| has_sky);
        if backdrop.sky != sky {
            backdrop.sky = sky;
        }
        // A camera that jumps is only turned on after this.
        let is_moved = camera.is_active || place.is_changed();
        // All views share this, because no two of them look from different places at once.
        if is_moved || scenery.is_changed() {
            let shown = match *scenery {
                Scenery::Cut if !is_inside => Visibility::Hidden,
                _ => Visibility::Inherited,
            };
            show(&mut visibilities, land.outside, shown);
        }
    }
}

/// Shows or hides a part of the map.
fn show(visibilities: &mut Query<&mut Visibility>, part: Option<Entity>, shown: Visibility) {
    if let Some(mut visibility) = part.and_then(|part| visibilities.get_mut(part).ok()) {
        visibility.set_if_neq(shown);
    }
}

/// Returns the projection of a camera whose picture has this size.
fn clip_of(camera: &Camera, projection: &Projection, size: Vec2) -> Mat4 {
    let mut projection = projection.clone();
    projection.update(size.x, size.y);
    match &camera.sub_camera_view {
        Some(part) => projection.get_clip_from_view_for_sub(part),
        None => projection.get_clip_from_view(),
    }
}

/// Takes over the size that was meant for this frame, and returns it.
fn go_on(mut halved: Mut<Halved>) -> Option<UVec2> {
    if halved.now != halved.next {
        halved.now = halved.next;
    }
    halved.now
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

/// Draws maps only for views that need a new picture of them, and characters for all while there are any.
pub(super) fn rest(
    views: Query<(&Camera, &Rest, &Backdrop, &TemporalJitter), Without<MapView>>,
    mut cameras: Query<
        (
            &ChildOf,
            &mut Camera,
            &mut TemporalJitter,
            &mut RenderLayers,
            Has<CastView>,
        ),
        With<MapView>,
    >,
    characters: Query<&InheritedVisibility, With<Rig>>,
) {
    let has_cast = characters.iter().any(|visibility| visibility.get());
    for (ChildOf(view), mut camera, mut jitter, mut layers, is_cast) in &mut cameras {
        let Ok((view, rest, backdrop, own)) = views.get(*view) else {
            continue;
        };
        let is_active = view.is_active
            && match is_cast {
                true => has_cast,
                false => rest.needs_map && backdrop.version > 0,
            };
        let layer = if is_cast { CAST_LAYER } else { MAP_LAYER };
        layers.set_if_neq(match is_cast || has_cast && rest.has_shadows {
            true => RenderLayers::from_layers(&[layer, SUNS_LAYER]),
            false => RenderLayers::layer(layer),
        });
        // Characters are averaged with the view, and the map with its voxels.
        if is_cast {
            jitter.offset = own.offset;
        }
        if camera.is_active != is_active {
            camera.is_active = is_active;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
