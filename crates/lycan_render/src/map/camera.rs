//! Has the cameras that draw the map, each of which sees the same as its parent.

use bevy::camera::visibility::RenderLayers;
use bevy::camera::{
    CameraOutputMode, CameraProjection, Hdr, ImageRenderTarget, RenderTarget, SubCameraView,
};
use bevy::core_pipeline::prepass::DepthPrepass;
use bevy::core_pipeline::tonemapping::{DebandDither, Tonemapping};
use bevy::image::ToExtents;
use bevy::light::cluster::ClusterConfig;
use bevy::math::Vec3A;
use bevy::pbr::ScreenSpaceTransmission;
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::extract_component::ExtractComponent;
use bevy::render::occlusion_culling::OcclusionCulling;
use bevy::render::render_resource::{TextureFormat, TextureUsages};

use super::haze::Haze;
use super::land::Land;
use super::probes;
use super::{MAP_LAYER, Scenery};
use crate::rest::{Halved, Rest};

/// Is how far away the map can be seen in meters, which is much more than its size.
const FAR: f32 = 10_000.0;
/// Is the largest picture for which Bevy can tell what is hidden.
const LARGEST: u32 = 4096;

/// Is the camera that draws the map for its parent.
#[derive(Clone, Component, Copy, Debug, Default, ExtractComponent)]
#[extract_app(RenderApp)]
pub struct MapView {
    /// Is the projection of the parent.
    pub(super) clip: Mat4,
    /// Points to the sun of the map.
    pub(super) sun: Vec3,
    /// Is the texture of the sky, even where only haze has its colors.
    pub(crate) sky: Option<AssetId<Image>>,
}

impl MapView {
    /// Returns whether things look smaller when they are farther away.
    pub(super) fn has_perspective(&self) -> bool {
        self.clip.w_axis.w == 0.0
    }
}

/// Names the camera that draws the map for a view.
#[derive(Clone, Component, Copy, Debug, ExtractComponent)]
#[extract_app(RenderApp)]
pub struct Backdrop {
    pub(crate) camera: Entity,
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

/// Adds a camera for the map to one that draws everything else.
///
/// `order` has to be lower than that of the other one.
pub fn add_camera(commands: &mut Commands, images: &mut Assets<Image>, view: Entity, order: isize) {
    // Nobody looks at this picture, but Bevy would draw nothing without it.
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
                clear_color: ClearColorConfig::None,
                output_mode: CameraOutputMode::Skip,
                ..default()
            },
            RenderTarget::Image(picture.into()),
            Projection::custom(Copied(Mat4::IDENTITY)),
            (MapView::default(), Haze::default()),
            (Hdr, Msaa::Off, DepthPrepass, OcclusionCulling),
            // Water and glass get the picture of everything behind them from `blur`.
            ScreenSpaceTransmission {
                steps: 0,
                ..default()
            },
            // The colors have to stay as they are until the voxels are in front of them.
            (Tonemapping::None, DebandDither::Disabled),
            ClusterConfig::Single,
            // Shaders stay the same with a picture that reflects nothing, wherever the camera is.
            (
                AmbientLight::default(),
                probes::reflection(probes::BLACK, 1.0),
            ),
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

/// Lets each camera for the map see the same as its parent.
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
        let is_shown = *scenery != Scenery::Hidden;
        let is_inside = is_shown && has_perspective && land.contains(place.translation);
        // A map that is cut open would look odd in front of a sky.
        let has_sky = is_inside || has_perspective && *scenery == Scenery::Whole;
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

/// Draws maps only for views that need a new picture of them.
pub(super) fn rest(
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
