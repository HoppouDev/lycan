//! Moves the camera, and lets a view that rests become smooth.

use std::f32::consts::FRAC_PI_2;
use std::time::Duration;

use crate::colors;
use crate::words::METERS;
use bevy::anti_alias::fxaa::Fxaa;
use bevy::camera::visibility::RenderLayers;
use bevy::camera::{Hdr, RenderTarget, SubCameraView};
use bevy::camera_controller::pan_orbit_camera::prelude::*;
use bevy::core_pipeline::prepass::DepthPrepass;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::light::cluster::ClusterConfig;
use bevy::prelude::*;
use bevy::render::camera::TemporalJitter;
use bevy::render::view::NoIndirectDrawing;
use bevy::window::RequestRedraw;

use crate::map::{self, Backdrop, Terrain};
use crate::people::{Chosen, Crowd, VIEW_LAYER, YOU};
use crate::render::{Halved, Look, Rays, Rest};
use crate::settings::{Settings, Viewpoint};
use crate::status::Status;
use crate::viewer::color;
use crate::volume::{Built, Voxels};

/// Is how many frames of people are averaged, after which their edges don't get any smoother.
pub(crate) const STILL: u32 = 16;

/// Points to the sun without a map that has one, high enough to light most ways.
pub(crate) const SUN: Vec3 = Vec3::new(-0.5, 0.75, 0.45);

/// Is how high the eyes of a player are in meters.
pub(crate) const EYES: f32 = 52.0 * METERS;
/// Is how near the camera comes to someone it starts to follow, in meters.
pub(crate) const FOLLOW_DISTANCE: f32 = 14.0;
/// Is how much closer the camera comes to a place that was clicked.
const CLOSER: f32 = 0.4;
/// Is how far a held key moves the map in 2D in a second, as a part of how far away it is.
const SPEED: f32 = 1.0;
/// Is how many times faster everything moves with `Shift`.
const HURRY: f32 = 4.0;
/// Are the slowest and the fastest flight in 3D, in meters per second.
const FLIGHTS: [f32; 2] = [1.0, 500.0];
/// Is how much the wheel changes that speed, which makes each notch a quarter faster.
const THROTTLE: f32 = 0.0037;
/// Is how far the camera turns when the mouse moves by one step, in radians.
const LOOK: f32 = 0.0015;
/// Is as near as the camera goes by itself, in meters.
const NEAREST: f32 = 5.0;
/// Is how long the camera takes for a way, which is enough to see where it goes.
const GLIDE: Duration = Duration::from_millis(250);
/// Is how long the view takes to move aside for a card, in seconds.
const ASIDE: f32 = 0.08;
/// Is how far the mouse can slip in a click, in pixels.
pub(crate) const SLIP: f32 = 4.0;
/// Is how much of the free space everything takes, so that nothing touches a card.
const FILLED: f32 = 0.94;
/// Is from where the camera looks at everything, because most ways are visible from there.
pub(crate) const SIDE: Vec3 = Vec3::new(-0.35, 0.75, 0.9);
/// Is how much faster the wheel zooms than Slint scrolls, which is right for a list.
const WHEEL: f32 = 2.5;
/// Is how far the view reaches up at a distance of 1, which makes it 90° wide with 16:9.
///
/// As in most games, a wider window shows more at its sides, and not less above.
const REACH: f32 = 9.0 / 16.0;
/// Is how high a camera in 2D is above what it looks at in meters, so that nothing is behind it.
const HIGH: f32 = 2000.0;

/// Is the part of the view that no card covers, in pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Resource)]
pub(crate) struct Room(pub(crate) Rect);

/// Is the camera that the user moves.
#[derive(Component, Debug)]
pub(crate) struct View;

/// Tells that something in the view changed, so that averaging has to start over.
#[derive(Debug, Default, Resource)]
pub(crate) struct Stir(pub(crate) bool);

/// Tells how soon the next picture is worth drawing.
#[derive(Debug, Default, Resource)]
pub(crate) struct Motion {
    /// Is how long it takes until anyone has moved far enough to see it, while people move at all.
    pub(crate) next: Option<Duration>,
    /// Is set while the program draws less often than it could.
    pub(crate) is_calm: bool,
    /// Says whether the window has the focus, without which the map stands still.
    pub(crate) has_focus: bool,
}

/// Is what the mouse does to the view, with places in pixels from its upper left corner.
#[derive(Clone, Copy, Debug, Message, PartialEq)]
pub(crate) enum Touch {
    Press {
        place: Vec2,
        /// Is false for buttons that only drag.
        picks: bool,
    },
    Move(Vec2),
    /// Is how far the mouse moved while the window holds it, so that it has no place.
    Turn(Vec2),
    Release {
        /// Chooses someone in addition to others.
        adds: bool,
    },
    Scroll {
        place: Vec2,
        by: f32,
    },
    /// Is a second click at the same place.
    Again(Vec2),
}

/// Is a click on a place in the view.
#[derive(Clone, Copy, Debug, Message, PartialEq)]
pub(crate) struct Click {
    pub(crate) place: Vec2,
    pub(crate) adds: bool,
    /// Is what is at that place in the world, for a second click.
    pub(crate) again: Option<Vec3>,
}

/// Is what the mouse holds.
#[derive(Debug, Default)]
pub(crate) struct Hand {
    /// Is where a button was pressed, and whether it can pick someone there.
    pressed: Option<(Vec2, bool)>,
    last: Vec2,
    is_dragging: bool,
}

/// Is where held keys move the view.
#[derive(Debug, Default, Resource)]
pub(crate) struct Drive {
    /// Goes to the right and ahead.
    pub(crate) way: Vec2,
    pub(crate) is_fast: bool,
}

/// Is how fast the camera flies in 3D, in meters per second.
#[derive(Debug, Resource)]
pub(crate) struct Flight(f32);

impl Default for Flight {
    fn default() -> Self {
        Flight(25.0)
    }
}

impl Flight {
    /// Flies faster or slower by how far the wheel turned, in equal factors.
    fn change(&mut self, by: f32) {
        let [slowest, fastest] = FLIGHTS;
        self.0 = (self.0 * (by * THROTTLE).exp()).clamp(slowest, fastest);
    }
}

/// Asks the camera to go somewhere.
#[derive(Clone, Copy, Debug, Message, PartialEq)]
pub(crate) enum Move {
    /// Shows all of a new recording at once.
    Start,
    Everything,
    /// Changes the distance by a factor.
    Zoom(f32),
    /// Changes to 2D, which looks from above with north up, or back to 3D.
    Above,
    /// Turns around what is in the middle, by an angle in degrees.
    Turn(f32),
    /// Looks further up, by an angle in degrees.
    Tilt(f32),
    /// Comes closer to a place.
    Closer(Vec3),
}

/// Is where the camera is and looks.
#[derive(Clone, Copy, Debug)]
struct Pose {
    /// Is the place in the middle of the view.
    center: Vec3,
    turn: Quat,
    /// Is how far away the center is. In 2D, it is from where a camera in 3D would see as much.
    distance: f32,
}

impl Pose {
    /// Returns the pose of a camera whose middle is this far away, in a view with this height.
    fn new(transform: &Transform, projection: &Projection, away: f32, height: f32) -> Pose {
        let distance = match projection {
            Projection::Orthographic(flat) => flat.scale * height / span(1.0),
            _ => away,
        };
        Pose {
            center: transform.translation + *transform.forward() * away,
            turn: transform.rotation,
            distance: distance.max(NEAREST),
        }
    }

    /// Returns whether the pose looks straight down with north up.
    fn is_above(self) -> bool {
        self.turn.dot(from_above()).abs() > 1.0 - 1e-6
    }

    /// Returns a projection without perspective, for a view with this height.
    fn flat(self, height: f32) -> Projection {
        Projection::Orthographic(OrthographicProjection {
            scale: span(self.distance) / height,
            far: 2.0 * HIGH,
            ..OrthographicProjection::default_3d()
        })
    }

    fn transform(self) -> Transform {
        let eye = self.center + self.turn * Vec3::Z * self.distance;
        Transform::from_translation(eye).with_rotation(self.turn)
    }

    /// Looks further up by an angle, but never beyond straight up or down.
    fn tilted(self, angle: f32) -> Pose {
        Pose {
            turn: tilted(self.turn, angle),
            ..self
        }
    }

    /// Returns the pose on the way to another one, where 1 is the end.
    fn toward(self, other: Pose, share: f32) -> Pose {
        Pose {
            center: self.center.lerp(other.center, share),
            turn: self.turn.slerp(other.turn, share),
            // Equal factors look like an even speed.
            distance: self.distance * (other.distance / self.distance).powf(share),
        }
    }
}

/// Is a way that the camera takes by itself.
#[derive(Clone, Copy, Debug)]
struct Way {
    from: Pose,
    to: Pose,
    passed: Duration,
}

/// Is what the camera does by itself.
#[derive(Debug, Default, Resource)]
pub(crate) struct Pilot {
    way: Option<Way>,
    /// Shows a map in 2D, which always looks straight down with north up.
    pub(crate) is_flat: bool,
    /// Is false after the camera went somewhere else.
    pub(crate) shows_everything: bool,
    /// Is who was followed in the last frame, and where they were.
    person: Option<(u16, Vec3)>,
    /// Is where the camera was before it went into someone's eyes.
    before: Option<Transform>,
}

impl Pilot {
    /// Leaves the camera to the user.
    fn let_go(&mut self) {
        (self.way, self.shows_everything) = (None, false);
    }

    /// Returns the pilot of a new recording, which stays in 2D or 3D.
    pub(crate) fn start_over(&self) -> Pilot {
        Pilot {
            is_flat: self.is_flat,
            ..default()
        }
    }

    /// Moves the way of the camera along with it.
    fn carry(&mut self, by: Vec3) {
        if let Some(way) = &mut self.way {
            way.from.center += by;
            way.to.center += by;
        }
    }

    fn go(&mut self, from: Pose, mut to: Pose) {
        if self.is_flat {
            to.turn = from_above();
        }
        self.way = Some(Way {
            from,
            to,
            passed: Duration::ZERO,
        });
    }
}

/// Looks further up by an angle, but never beyond straight up or down.
fn tilted(turn: Quat, angle: f32) -> Quat {
    let now = (turn * Vec3::NEG_Z).y.clamp(-1.0, 1.0).asin();
    let by = (now + angle).clamp(-FRAC_PI_2, FRAC_PI_2) - now;
    turn * Quat::from_rotation_x(by)
}

/// Looks where the mouse moves, on the spot or around someone.
fn look_around(transform: &mut Transform, person: Option<Vec3>, by: Vec2) {
    let before = transform.rotation;
    let turned = Quat::from_rotation_y(-by.x * LOOK) * before;
    transform.rotation = tilted(turned, -by.y * LOOK).normalize();
    if let Some(center) = person {
        let away = before.inverse() * (transform.translation - center);
        transform.translation = center + transform.rotation * away;
    }
}

/// Returns the turn of a camera that looks straight down with north up.
fn from_above() -> Quat {
    Transform::default()
        .looking_to(Vec3::NEG_Y, Vec3::NEG_Z)
        .rotation
}

/// Returns how many meters a camera in 3D sees from top to bottom at a distance.
fn span(distance: f32) -> f32 {
    2.0 * distance * REACH
}

/// Returns the projection of a camera in 3D.
fn deep() -> Projection {
    Projection::Perspective(PerspectiveProjection {
        fov: 2.0 * REACH.atan(),
        ..default()
    })
}

/// Returns whether a camera has no perspective.
pub(crate) fn is_flat(camera: &Camera) -> bool {
    camera.clip_from_view().w_axis.w == 1.0
}

/// Returns how many meters the view shows from top to bottom, for what is this far away.
pub(crate) fn height(camera: &Camera, distance: f32) -> f32 {
    let far = if is_flat(camera) { 1.0 } else { distance };
    2.0 * far / camera.clip_from_view().y_axis.y
}

/// Returns how far the free part of a view reaches at a distance of 1, to the side and up.
fn slope(room: Rect, size: Vec2) -> Vec2 {
    let share = if room.is_empty() {
        Vec2::ONE
    } else {
        room.size() / size
    };
    share * size / size.y * span(1.0) / 2.0
}

/// Returns where a camera is as near as it can be to see all places.
fn everything(places: impl Iterator<Item = Vec3>, is_flat: bool, slope: Vec2) -> Pose {
    let turn = match is_flat {
        true => from_above(),
        false => {
            Transform::from_translation(SIDE)
                .looking_at(Vec3::ZERO, Vec3::Y)
                .rotation
        }
    };
    let slope = slope * FILLED;
    let to_view = turn.inverse();
    // The view ends in four planes, and each of them touches the place that is farthest out.
    let mut out = [Vec2::MIN; 2];
    let mut depth = [f32::MAX, f32::MIN];
    for place in places.map(|place| to_view * place) {
        // In 2D, places don't get larger when they are nearer.
        let near = slope * if is_flat { 0.0 } else { place.z };
        out = [out[0].max(near - place.xy()), out[1].max(near + place.xy())];
        depth = [depth[0].min(place.z), depth[1].max(place.z)];
    }
    let middle = (out[1] - out[0]) / 2.0;
    let eye = ((out[0] + out[1]) / 2.0 / slope).max_element();
    // Turning goes around the middle of everything, and not around its nearest place.
    let center = (depth[0] + depth[1]) / 2.0;
    Pose {
        center: turn * middle.extend(center),
        turn,
        distance: (eye - if is_flat { 0.0 } else { center }).max(NEAREST),
    }
}

/// Returns the smaller distance of two things that a ray may have hit.
fn nearest(one: Option<f32>, other: Option<f32>) -> Option<f32> {
    one.into_iter().chain(other).min_by(f32::total_cmp)
}

/// Returns how far away the middle of the view is.
pub(crate) fn middle(
    voxels: &Voxels,
    terrain: &mut Terrain,
    transform: &Transform,
    controller: &PanOrbitCamera,
    rays: &Rays,
) -> f32 {
    let (eye, forward) = (transform.translation, transform.forward());
    let hit = nearest(
        voxels.hit(eye, *forward, rays.least),
        terrain.hit(Ray3d::new(eye, forward)),
    );
    // Without anything there, it is as far away as what the camera turns around.
    hit.unwrap_or(controller.last_anchor_depth().abs() as f32)
}

/// Plans the ways that were asked for.
pub(crate) fn plan(
    mut asked: MessageReader<Move>,
    camera: Single<(&Camera, &Transform, &Projection, &PanOrbitCamera, &Rays), With<View>>,
    room: Res<Room>,
    built: Option<Res<Built>>,
    mut terrain: Terrain,
    crowd: Res<Crowd>,
    chosen: Res<Chosen>,
    mut settings: ResMut<Settings>,
    mut pilot: ResMut<Pilot>,
) {
    let (camera, transform, projection, controller, rays) = *camera;
    for ask in asked.read() {
        let (Some(built), Some(size)) = (&built, camera.logical_viewport_size()) else {
            continue;
        };
        // A map can't be turned.
        if pilot.is_flat && matches!(ask, Move::Turn(_) | Move::Tilt(_)) {
            continue;
        }
        let slope = slope(room.0, size);
        let everything = |is_flat| everything(built.places(), is_flat, slope);
        let person = crowd.find(chosen.last().unwrap_or(YOU));
        let person = person.map(|person| (person, person.place + Vec3::Y * EYES));
        let distance = match (settings.viewpoint, person) {
            (Viewpoint::Follow, Some((_, eyes))) => transform.translation.distance(eyes),
            _ => built.voxels.try_read().map_or(FOLLOW_DISTANCE, |voxels| {
                middle(&voxels, &mut terrain, transform, controller, rays)
            }),
        };
        let now = Pose::new(transform, projection, distance, size.y);
        // Another key press adds to a way that is not finished.
        let mut goal = pilot.way.map_or(now, |way| way.to);
        if settings.viewpoint == Viewpoint::Eyes
            && let Some((person, eyes)) = person
        {
            // Moving the camera leaves their eyes, but stays with them.
            settings.viewpoint = Viewpoint::Follow;
            (pilot.before, pilot.person) = (None, Some((person.player, person.place)));
            goal = Pose {
                center: eyes,
                distance: FOLLOW_DISTANCE,
                ..now
            };
        }
        pilot.is_flat ^= *ask == Move::Above;
        let is_flat = pilot.is_flat;
        let showed_everything = std::mem::take(&mut pilot.shows_everything);
        let goal = match *ask {
            Move::Start | Move::Everything => everything(is_flat),
            Move::Above if showed_everything => everything(is_flat),
            Move::Above => Pose {
                turn: everything(is_flat).turn,
                ..goal
            },
            Move::Zoom(factor) => Pose {
                distance: (goal.distance * factor).max(NEAREST),
                ..goal
            },
            Move::Turn(angle) => Pose {
                turn: Quat::from_rotation_y(angle.to_radians()) * goal.turn,
                ..goal
            },
            Move::Tilt(angle) => goal.tilted(angle.to_radians()),
            Move::Closer(place) => {
                settings.viewpoint = Viewpoint::Free;
                let away = match is_flat {
                    true => now.distance,
                    false => transform.translation.distance(place),
                };
                Pose {
                    center: place,
                    distance: (away * CLOSER).max(NEAREST),
                    ..now
                }
            }
        };
        let is_everything = matches!(ask, Move::Start | Move::Everything);
        pilot.shows_everything = is_everything || (showed_everything && *ask == Move::Above);
        pilot.go(if *ask == Move::Start { goal } else { now }, goal);
    }
}

/// Returns the direction to the right and ahead for a camera.
///
/// A map stays at its height, and in 3D the camera flies to where it looks.
fn heading(turn: Quat, way: Vec2, is_flat: bool) -> Vec3 {
    // Two keys together must not be faster than one.
    let way = way.clamp_length_max(1.0);
    let ahead = if is_flat { Vec3::Y } else { Vec3::NEG_Z };
    turn * (Vec3::X * way.x + ahead * way.y)
}

/// Moves the camera while keys for it are held.
pub(crate) fn drive(
    asked: Res<Drive>,
    flight: Res<Flight>,
    camera: Single<(&Camera, &mut Transform, &Projection), With<View>>,
    time: Res<Time<Real>>,
    mut settings: ResMut<Settings>,
    mut pilot: ResMut<Pilot>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    let (camera, mut transform, projection) = camera.into_inner();
    let Some(size) = camera.logical_viewport_size() else {
        return;
    };
    if asked.way == Vec2::ZERO {
        return;
    }
    let is_flat = is_flat(camera);
    // A map moves by the same part of the window, however much of it is shown.
    let speed = match is_flat {
        true => Pose::new(&transform, projection, HIGH, size.y).distance * SPEED,
        false => flight.0,
    };
    let speed = speed * if asked.is_fast { HURRY } else { 1.0 };
    // Someone who is followed would stay in the middle.
    if settings.viewpoint != Viewpoint::Free {
        settings.viewpoint = Viewpoint::Free;
    }
    // Whoever leaves someone's eyes goes on from there.
    pilot.before = None;
    pilot.shows_everything = false;
    // The first frame after a pause took as long as the pause.
    let seconds = time.delta().min(GLIDE / 8).as_secs_f32();
    let by = heading(transform.rotation, asked.way, is_flat) * speed * seconds;
    transform.translation += by;
    pilot.carry(by);
    redraw.write(RequestRedraw);
}

/// Keeps the middle of the view in the middle of the part that no card covers.
pub(crate) fn make_room(
    room: Res<Room>,
    images: Res<Assets<Image>>,
    camera: Single<(&mut Camera, &RenderTarget), With<View>>,
    time: Res<Time<Real>>,
    mut last: Local<Option<Vec2>>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    let (mut camera, target) = camera.into_inner();
    let RenderTarget::Image(target) = target else {
        return;
    };
    let Some(image) = images.get(&target.handle) else {
        return;
    };
    let size = image.size().as_vec2() / target.scale_factor;
    let wanted = shift(room.0, size);
    let shift = match *last {
        Some(last) if last.distance(wanted) > 0.5 => {
            redraw.write(RequestRedraw);
            last.lerp(wanted, 1.0 - (-time.delta_secs() / ASIDE).exp())
        }
        _ => wanted,
    };
    *last = Some(shift);
    let view = SubCameraView {
        full_size: image.size(),
        offset: shift * target.scale_factor,
        size: image.size(),
    };
    if camera.sub_camera_view != Some(view) {
        camera.sub_camera_view = Some(view);
    }
}

/// Returns how far the picture moves so that its middle is in the middle of the free part.
fn shift(room: Rect, size: Vec2) -> Vec2 {
    match room.is_empty() {
        true => Vec2::ZERO,
        false => size / 2.0 - room.center(),
    }
}

/// Moves the camera along its way.
pub(crate) fn glide(
    camera: Single<
        (
            &Camera,
            &mut Transform,
            &mut Projection,
            &mut PanOrbitCamera,
        ),
        With<View>,
    >,
    time: Res<Time<Real>>,
    mut pilot: ResMut<Pilot>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    let is_flat = pilot.is_flat;
    let Some(way) = &mut pilot.bypass_change_detection().way else {
        return;
    };
    let (camera, mut transform, mut projection, mut controller) = camera.into_inner();
    let Some(size) = camera.logical_viewport_size() else {
        return;
    };
    let share = (way.passed.as_secs_f32() / GLIDE.as_secs_f32()).min(1.0);
    let mut pose = way.from.toward(way.to, share * share * (3.0 - 2.0 * share));
    // Without perspective, nobody could see how the camera turns, so it only loses it afterwards.
    if is_flat && pose.is_above() {
        *projection = pose.flat(size.y);
        pose.distance = HIGH;
    } else if matches!(*projection, Projection::Orthographic(_)) {
        *projection = deep();
    }
    *transform = pose.transform();
    controller.current_motion = motion::CurrentMotion::Stationary;
    controller.last_anchor_depth = f64::from(-pose.distance);
    // The first frame after a pause took as long as the pause.
    way.passed += time.delta().min(GLIDE / 8);
    if share >= 1.0 {
        pilot.way = None;
    }
    redraw.write(RequestRedraw);
}

/// Returns everything that a camera for voxels needs.
pub(crate) fn camera(
    image: Handle<Image>,
    order: isize,
    sub_camera_view: Option<SubCameraView>,
) -> impl Bundle {
    (
        Camera3d::default(),
        Camera {
            order,
            sub_camera_view,
            clear_color: color(colors::NIGHT).into(),
            ..default()
        },
        RenderTarget::Image(image.into()),
        Hdr,
        Msaa::Off,
        DepthPrepass,
        // There are no lamps, and too few figures to let the graphics card pick them.
        ClusterConfig::Single,
        NoIndirectDrawing,
        // Other curves would change the colors, which the legend explains.
        Tonemapping::Linear,
        TemporalJitter::default(),
        RenderLayers::layer(VIEW_LAYER),
    )
}

/// Creates the camera and the light for figures.
pub(crate) fn create(world: &mut World, picture: Handle<Image>) {
    world.spawn((
        DirectionalLight {
            illuminance: 1800.0,
            ..default()
        },
        Transform::from_translation(SUN).looking_at(Vec3::ZERO, Vec3::Y),
        RenderLayers::layer(VIEW_LAYER),
    ));
    let controller = PanOrbitCamera {
        perspective: projections::PerspectiveSettings {
            near_clip_limits: 0.05..1.0,
            ..default()
        },
        orthographic: projections::OrthographicSettings {
            near_clip_limits: HIGH..HIGH,
            ..default()
        },
        zoom_limits: zoom::ZoomLimits {
            min_size_per_pixel: 0.001,
            max_size_per_pixel: 5.0,
            zoom_through_objects: true,
        },
        ..default()
    };
    let view = world.spawn((
        View,
        camera(picture, -1, None),
        deep(),
        Transform::default(),
        controller,
        Rays::default(),
        Look::default(),
        Rest::new(Look::default().frames()),
        Halved::default(),
        Fxaa::default(),
    ));
    let view = view.id();
    world.resource_scope(|world, mut images: Mut<Assets<Image>>| {
        map::add_camera(&mut world.commands(), &mut images, view, -3);
    });
    world.flush();
}

/// Returns the point under the mouse as the camera sees it, at the depth of the voxels or the map
/// there, or of the last such point.
fn anchor(
    mouse: Vec2,
    (camera, transform, controller): (&Camera, &GlobalTransform, &PanOrbitCamera),
    rays: &Rays,
    built: Option<&Built>,
    terrain: &mut Terrain,
) -> Option<bevy::math::DVec3> {
    let ray = camera.viewport_to_world(transform, mouse).ok()?;
    let voxels = built.and_then(|built| built.voxels.try_read().ok());
    let hit = voxels.and_then(|voxels| voxels.hit(ray.origin, *ray.direction, rays.least));
    let hit = nearest(hit, terrain.hit(ray));
    let to_view = transform.affine().inverse();
    let origin = to_view.transform_point3(ray.origin).as_dvec3();
    let direction = to_view.transform_vector3(*ray.direction).as_dvec3();
    let distance = match hit {
        Some(distance) => f64::from(distance),
        None => (controller.last_anchor_depth() - origin.z) / direction.z,
    };
    Some(origin + direction * distance)
}

/// Lets the mouse look around in 3D, and move the map in 2D.
///
/// The wheel changes how fast the camera flies, or how near it is where it doesn't fly.
pub(crate) fn steer(
    mut touches: MessageReader<Touch>,
    mut hand: Local<Hand>,
    camera: Single<
        (
            &Camera,
            &GlobalTransform,
            &Rays,
            &mut Transform,
            &mut PanOrbitCamera,
        ),
        With<View>,
    >,
    built: Option<Res<Built>>,
    mut terrain: Terrain,
    followed: Followed,
    mut pilot: ResMut<Pilot>,
    mut flight: ResMut<Flight>,
    mut status: ResMut<Status>,
    mut moves: MessageWriter<Move>,
    mut clicks: MessageWriter<Click>,
) {
    let (camera, transform, rays, mut pose, mut controller) = camera.into_inner();
    let (mut moved, mut scrolled) = (Vec2::ZERO, 0.0);
    let mut find = |place, controller: &PanOrbitCamera| {
        anchor(
            place,
            (camera, transform, controller),
            rays,
            built.as_deref(),
            &mut terrain,
        )
    };
    let has_eyes = followed.eyes().is_some();
    let person = followed.place().map(|place| place + Vec3::Y * EYES);
    // Stopping on the way to 2D would leave the camera at any angle.
    let is_turning = pilot.is_flat && !is_flat(camera);
    for touch in touches.read() {
        match *touch {
            Touch::Press { place, picks } => {
                *hand = Hand {
                    pressed: Some((place, picks)),
                    last: place,
                    is_dragging: false,
                };
            }
            Touch::Move(place) => {
                let Some((start, _)) = hand.pressed else {
                    continue;
                };
                if is_turning {
                    continue;
                }
                if !hand.is_dragging && place.distance(start) > SLIP {
                    hand.is_dragging = true;
                    if has_eyes {
                        moves.write(Move::Zoom(1.0));
                        continue;
                    }
                    pilot.let_go();
                    if pilot.is_flat {
                        let below = find(start, &controller);
                        controller.start_pan(below);
                    }
                }
                if hand.is_dragging {
                    moved += place - hand.last;
                }
                hand.last = place;
            }
            Touch::Turn(by) => {
                if hand.pressed.is_some() && !is_turning {
                    hand.is_dragging = true;
                    moved += by;
                }
            }
            Touch::Release { adds } => {
                if hand.is_dragging {
                    controller.end_move();
                } else if let Some((place, true)) = hand.pressed {
                    clicks.write(Click {
                        place,
                        adds,
                        again: None,
                    });
                }
                *hand = Hand::default();
            }
            Touch::Scroll { .. } if has_eyes => drop(moves.write(Move::Zoom(1.0))),
            Touch::Scroll { .. } if is_turning => {}
            Touch::Scroll { by, .. } if !pilot.is_flat && person.is_none() => {
                flight.change(by);
                // Anything else that is there matters more.
                if matches!(*status, Status::Idle | Status::Speed(_)) {
                    *status = Status::Speed(flight.0);
                }
            }
            Touch::Scroll { place, by } => {
                pilot.let_go();
                scrolled += by * WHEEL;
                if !controller.is_actively_controlled() {
                    let below = find(place, &controller);
                    controller.start_zoom(below);
                }
            }
            Touch::Again(place) => {
                if let Some(below) = find(place, &controller) {
                    clicks.write(Click {
                        place,
                        adds: false,
                        again: Some(transform.transform_point(below.as_vec3())),
                    });
                }
            }
        }
    }
    // Each change of the camera draws the view again, also one by nothing.
    if !pilot.is_flat && !has_eyes && moved != Vec2::ZERO {
        // Someone who is followed stays in the middle.
        look_around(&mut pose, person, std::mem::take(&mut moved));
    }
    push(&mut controller, moved, scrolled);
}

/// Moves and zooms the camera where it does not fly.
fn push(controller: &mut PanOrbitCamera, moved: Vec2, scrolled: f32) {
    if controller.motion_inputs().is_none() {
        return;
    }
    controller.send_screenspace_input(moved);
    controller.send_zoom_input(scrolled);
    let window = controller.smoothing.zoom.mul_f32(2.0);
    let is_zooming = controller.current_motion.is_zooming_only();
    let inputs = controller.motion_inputs();
    if is_zooming && inputs.is_some_and(|inputs| inputs.zoom_velocity_abs(window) <= 0.0) {
        controller.end_move();
    }
}

/// Finds the person whom the camera follows.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct Followed<'w> {
    settings: Res<'w, Settings>,
    chosen: Res<'w, Chosen>,
    crowd: Res<'w, Crowd>,
}

impl Followed<'_> {
    /// Returns whose eyes the camera looks out of.
    pub(crate) fn eyes(&self) -> Option<u16> {
        (self.settings.viewpoint == Viewpoint::Eyes).then(|| self.player())
    }

    /// Returns whom the camera follows, which is the player who recorded when nobody is chosen.
    pub(crate) fn player(&self) -> u16 {
        self.chosen.last().unwrap_or(YOU)
    }

    /// Returns where they are, if there is such a person.
    fn place(&self) -> Option<Vec3> {
        if self.settings.viewpoint == Viewpoint::Free {
            return None;
        }
        Some(self.crowd.find(self.player())?.place)
    }
}

/// Moves the camera along with a person, or into their eyes.
pub(crate) fn follow(
    followed: Followed,
    camera: Single<(&Camera, &mut Transform, &Projection, &mut PanOrbitCamera), With<View>>,
    mut pilot: ResMut<Pilot>,
) {
    let (camera, mut transform, projection, mut controller) = camera.into_inner();
    let pilot = pilot.bypass_change_detection();
    let viewpoint = followed.settings.viewpoint;
    let is_free = viewpoint != Viewpoint::Eyes;
    if controller.enabled_motion.orbit != is_free {
        controller.enabled_motion = EnabledMotion {
            pan: is_free,
            orbit: is_free,
            zoom: is_free,
        };
    }
    if is_free && let Some(before) = pilot.before.take() {
        *transform = before;
    }
    let person = followed.crowd.find(followed.player());
    let Some(someone) = person.filter(|_| viewpoint != Viewpoint::Free) else {
        pilot.person = None;
        return;
    };
    let last = pilot.person.replace((someone.player, someone.place));
    if viewpoint == Viewpoint::Eyes {
        pilot.let_go();
        // Whoever is followed afterwards gets the camera from where it was before.
        pilot.person = None;
        pilot.before.get_or_insert(*transform);
        let turn = Quat::from_rotation_y(someone.yaw - FRAC_PI_2);
        let eyes = someone.place + Vec3::Y * EYES;
        transform.set_if_neq(Transform::from_translation(eyes).with_rotation(turn));
        return;
    }
    match last {
        Some((player, place)) if player == someone.player => {
            let way = someone.place - place;
            if way != Vec3::ZERO {
                transform.translation += way;
                pilot.carry(way);
            }
        }
        _ => {
            // Going from one person to another keeps the distance.
            let old = last.map(|(_, place)| transform.translation.distance(place + Vec3::Y * EYES));
            let center = someone.place + Vec3::Y * EYES;
            let away = transform.translation.distance(center).max(NEAREST);
            let height = camera.logical_viewport_size().map_or(1.0, |size| size.y);
            let now = Pose::new(&transform, projection, away, height);
            let old = old.map(|old| if is_flat(camera) { now.distance } else { old });
            let distance = old.unwrap_or(FOLLOW_DISTANCE).max(NEAREST);
            pilot.shows_everything = false;
            pilot.go(
                now,
                Pose {
                    center,
                    distance,
                    ..now
                },
            );
        }
    }
}

/// Is how long a frame may take in seconds before a moving camera gets half of the resolution.
///
/// It is more than a screen with 60 Hz takes, also when the game keeps the graphics card busy.
const SLOW: f32 = 1.0 / 40.0;
/// Is how much a frame counts for whether a camera is slow, so that single ones don't matter.
const PACE: f32 = 0.1;

/// Is how fast the view is drawn while the camera moves.
#[derive(Debug, Default)]
pub(crate) struct Pace {
    /// Is how long the last frames took in seconds.
    average: f32,
    is_slow: bool,
}

impl Pace {
    /// Counts a frame that took this many seconds, and returns whether the camera is slow.
    ///
    /// Once it is, it stays so until it rests, because the resolution must not flicker.
    fn is_slow(&mut self, seconds: f32) -> bool {
        // A single hiccup would otherwise outweigh all other frames.
        let seconds = seconds.min(2.0 * SLOW);
        self.average += (seconds - self.average) * PACE;
        self.is_slow |= self.average > SLOW;
        self.is_slow
    }
}

/// Is what a view looked like in the last frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Seen {
    eye: Mat4,
    clip: Mat4,
    size: UVec2,
    rays: [f32; 6],
    look: Look,
    /// Is 0 without a map.
    map: u32,
}

/// Is less than the time between two frames, also on fast screens.
const SOON: Duration = Duration::from_millis(5);

/// Averages a view that rests, and stops drawing it when it can't get any smoother.
pub(crate) fn rest(
    camera: Single<
        (
            &mut Camera,
            &Rays,
            &mut Rest,
            &mut TemporalJitter,
            &GlobalTransform,
            &Look,
            &mut Halved,
            &mut Fxaa,
            &Backdrop,
        ),
        With<View>,
    >,
    time: Res<Time<Real>>,
    mut pace: Local<Pace>,
    mut stir: ResMut<Stir>,
    motion: Res<Motion>,
    mut last: Local<Seen>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    let (mut camera, rays, mut rest, mut jitter, transform, look, mut halved, mut edges, backdrop) =
        camera.into_inner();
    let seen = Seen {
        eye: transform.to_matrix(),
        clip: camera.clip_from_view(),
        size: camera.physical_target_size().unwrap_or_default(),
        rays: [
            rays.least, rays.cold, rays.hot, rays.fog, rays.voxel, rays.low.x,
        ],
        look: *look,
        map: backdrop.version,
    };
    let is_stirred = std::mem::take(&mut stir.bypass_change_detection().0);
    let is_new = std::mem::replace(&mut *last, seen) != seen;
    if !is_new {
        *pace = Pace::default();
    }
    // People alone never lower the resolution, because they never rest while the game goes on.
    // The time since the view rested says nothing about how fast it is.
    // Neither does it while the program waits between frames on purpose.
    let is_paced = is_new && rest.frame == 0 && !motion.is_calm;
    let is_slow = is_paced && pace.is_slow(time.delta_secs());
    let half = seen.size.map(|side| side.div_ceil(2));
    let was_halved = halved.now.is_some();
    let next = is_slow.then_some(half);
    let is_resized = halved.now != next;
    halved.set_if_neq(Halved { next, ..*halved });
    // A halved frame can't be averaged with others, and neither can people who move.
    let is_moved = is_new || was_halved || is_resized;
    let is_different = is_moved || is_stirred;
    rest.is_live = motion.has_focus && backdrop.version > 0;
    let left = rest.go_on(is_different || motion.next.is_some());
    let needs_voxels = rest.needs_map;
    rest.needs_map |= is_moved || rest.is_live;
    let is_active =
        is_different || rest.is_live || needs_voxels || motion.next.is_none() && left > 0;
    if camera.is_active != is_active {
        camera.is_active = is_active;
    }
    // Averaging smooths edges better, but only once nothing moves.
    let is_single = rest.frame == 0;
    if edges.enabled != is_single {
        edges.enabled = is_single;
    }
    if is_active {
        jitter.offset = shake(rest.frame, camera.clip_from_view());
    }
    // The next frame may be the same as this one when people are slow or far away.
    let is_due = motion.next.is_some_and(|next| next < SOON);
    if is_due
        || rest.is_live
        || is_active && (is_new || was_halved || needs_voxels || motion.next.is_none())
    {
        redraw.write(RequestRedraw);
    }
}

/// Returns the offset that makes Bevy look at a place in a pixel for a frame of people.
pub(crate) fn shake(frame: u32, clip: Mat4) -> Vec2 {
    let offset = spread(frame);
    if clip.w_axis.w == 0.0 {
        return offset;
    }
    // Without perspective, Bevy scales it by the projection and by how far away something is.
    offset * 2.0 / (vec2(clip.x_axis.x, clip.y_axis.y) * HIGH)
}

/// Returns where in a pixel a frame looks, which fills it evenly over time.
pub(crate) fn spread(frame: u32) -> Vec2 {
    if frame == 0 {
        return Vec2::ZERO;
    }
    // This is the Halton sequence, whose points never clump together.
    let halton = |base: u32| {
        let (mut rest, mut share, mut sum) = (frame, 1.0, 0.0);
        while rest > 0 {
            share /= base as f32;
            sum += share * (rest % base) as f32;
            rest /= base;
        }
        sum
    };
    vec2(halton(2), halton(3)) - 0.5
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_camera_that_stays_slow_loses_resolution() {
        let mut pace = Pace::default();
        let hiccups = (0..600).map(|frame| if frame % 60 == 0 { 0.2 } else { 0.017 });
        assert!(hiccups.into_iter().all(|seconds| !pace.is_slow(seconds)));
        assert!((0..30).any(|_| pace.is_slow(0.033)));
        // It stays so for as long as the camera moves.
        assert!((0..100).all(|_| pace.is_slow(0.001)));
    }

    #[test]
    fn frames_spread_evenly_in_a_pixel() {
        for count in [STILL, Look::Fog.frames(), Look::Surface.frames()] {
            let places: Vec<Vec2> = (1..=count).map(spread).collect();
            assert!(places.iter().all(|place| place.abs().max_element() <= 0.5));
            let middle = places.iter().sum::<Vec2>() / count as f32;
            // Nobody sees a picture move by a twentieth of a pixel.
            assert!(middle.length() < 0.05, "{middle} after {count}");
        }
        assert_eq!(spread(0), Vec2::ZERO);
    }

    #[test]
    fn tilting_stops_straight_down_with_north_up() {
        let pose = Pose {
            center: Vec3::ZERO,
            turn: Quat::IDENTITY,
            distance: 10.0,
        };
        let below = pose.tilted(-2.0);
        assert!(below.turn.angle_between(from_above()) < 0.001);
        let back = below.tilted(FRAC_PI_2);
        assert!(back.turn.angle_between(pose.turn) < 0.001);
        assert_eq!(back.center, pose.center);
    }

    #[test]
    fn the_view_is_90_degrees_wide() {
        let mut projection = deep();
        projection.update(1600.0, 900.0);
        let edge = projection
            .get_clip_from_view()
            .project_point3(vec3(1.0, 0.0, -1.0));
        assert!((edge.x - 1.0).abs() < 1e-5, "{edge}");
    }

    #[test]
    fn keys_fly_where_the_camera_looks_and_keep_a_map_at_its_height() {
        let level = Transform::default().looking_to(Vec3::X, Vec3::Y).rotation;
        let up = level * Quat::from_rotation_x(FRAC_PI_2 / 2.0);
        for (turn, way, is_flat, there) in [
            (level, Vec2::Y, false, Vec3::X),
            (level, Vec2::X, false, Vec3::Z),
            (up, Vec2::Y, false, vec3(1.0, 1.0, 0.0).normalize()),
            (up, Vec2::NEG_X, false, Vec3::NEG_Z),
            // From above, ahead is north.
            (from_above(), Vec2::Y, true, Vec3::NEG_Z),
            (
                from_above(),
                Vec2::ONE,
                true,
                vec3(1.0, 0.0, -1.0).normalize(),
            ),
        ] {
            let moved = heading(turn, way, is_flat);
            assert!(moved.distance(there) < 0.001, "{moved} is not {there}");
        }
    }

    #[test]
    fn the_mouse_looks_around_on_the_spot_or_around_someone() {
        let start = Transform::from_xyz(0.0, 2.0, 10.0);
        let mut view = start;
        look_around(&mut view, None, vec2(100.0, 0.0));
        assert_eq!(view.translation, start.translation);
        assert!(view.forward().x > 0.1, "it looks to the right");
        look_around(&mut view, None, vec2(0.0, -100.0));
        assert!(view.forward().y > 0.1, "it looks up");
        // However far the mouse goes, the view never stands on its head.
        look_around(&mut view, None, vec2(0.0, -1e5));
        assert!(view.forward().y > 0.999 && view.up().y > -0.001);

        let center = Vec3::Y * 2.0;
        let mut view = start;
        look_around(&mut view, Some(center), vec2(300.0, 200.0));
        assert!((view.translation.distance(center) - 10.0).abs() < 0.001);
        let to_center = (center - view.translation).normalize();
        assert!(view.forward().distance(to_center) < 0.001);
    }

    #[test]
    fn the_wheel_changes_the_speed_in_equal_factors_up_to_a_limit() {
        let mut flight = Flight::default();
        let start = flight.0;
        flight.change(60.0);
        assert!((flight.0 / start - 1.25).abs() < 0.01);
        flight.change(-60.0);
        assert!((flight.0 - start).abs() < 0.001);
        flight.change(1e4);
        assert_eq!(flight.0, FLIGHTS[1]);
        flight.change(-1e5);
        assert_eq!(flight.0, FLIGHTS[0]);
    }

    #[test]
    fn everything_fills_the_space_between_the_cards() {
        let size = vec2(1600.0, 900.0);
        // It is much larger on one side, so its middle is not the middle of the view.
        let places = [
            vec3(-100.0, 0.0, -50.0),
            vec3(200.0, 60.0, 150.0),
            vec3(180.0, 0.0, -40.0),
            vec3(190.0, 30.0, 10.0),
        ];
        for (room, is_flat) in [
            (Rect::default(), false),
            (Rect::new(376.0, 0.0, 1600.0, 796.0), false),
            (Rect::new(376.0, 0.0, 1600.0, 796.0), true),
            (Rect::new(1200.0, 0.0, 1600.0, 900.0), true),
        ] {
            let view = SubCameraView {
                full_size: size.as_uvec2(),
                offset: shift(room, size),
                size: size.as_uvec2(),
            };
            let mut pose = everything(places.into_iter(), is_flat, slope(room, size));
            let mut projection = deep();
            if is_flat {
                projection = pose.flat(size.y);
                pose.distance = HIGH;
            }
            projection.update(size.x, size.y);
            let clip = projection.get_clip_from_view_for_sub(&view);
            let to_view = pose.transform().to_matrix().inverse();
            let seen = places.map(|place| {
                let place = clip.project_point3(to_view.transform_point3(place));
                (place.xy() * vec2(0.5, -0.5) + 0.5) * size
            });
            let free = match room.is_empty() {
                true => Rect::from_corners(Vec2::ZERO, size),
                false => room,
            };
            let low = seen.into_iter().reduce(Vec2::min).unwrap_or_default();
            let high = seen.into_iter().reduce(Vec2::max).unwrap_or_default();
            let filled = (high - low) / free.size();
            assert!(
                (filled.max_element() - FILLED).abs() < 0.01,
                "{filled} of {room:?}"
            );
            let sides = [low - free.min, free.max - high];
            assert!(
                sides[0].min(sides[1]).min_element() > 0.0,
                "{sides:?} in {room:?}"
            );
        }
    }
}
