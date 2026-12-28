//! Checks on the graphics card that the view shows what was calculated.

use std::f32::consts::FRAC_PI_2;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bevy::camera::RenderTarget;
use bevy::diagnostic::DiagnosticsStore;
use bevy::pbr::ViewLightEntities;
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::diagnostic::RenderDiagnosticsPlugin;
use bevy::render::occlusion_culling::OcclusionCulling;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};
use lycan_recording::samples::recording;
use lycan_recording::{MapId, PlayerId};
use lycan_render::{Land, Look, MapView, Rays, Rest, STILL, colors};

use crate::camera::{Drive, EYES, Motion, Move, Pilot, Stir, Touch};
use crate::map::Reading;
use crate::opening::Open;
use crate::people::{Chosen, Selection};
use crate::playback::Playback;
use crate::settings::{Settings, Viewpoint};
use crate::stage::Stage;
use crate::status::Status;
use crate::view::{Dimensions, View};
use crate::viewer::ViewerPlugin;
use crate::workshop::{Built, Source};

/// Is the size of the view that nobody sees.
const VIEW: UVec2 = UVec2::new(1000, 700);
/// Is long enough even for slow graphics cards.
const PATIENCE: Duration = Duration::from_secs(60);

/// Holds the picture of the view.
#[derive(Resource)]
struct Picture(Image);

/// Lets everything go on until something is true.
fn run_until(stage: &mut Stage, is_done: impl Fn(&mut World) -> bool) {
    let start = Instant::now();
    while !is_done(stage.world()) {
        assert!(start.elapsed() < PATIENCE, "this takes too long");
        stage.update();
    }
}

/// Returns whether the camera stands still.
///
/// A view that rests is not drawn any more, so a picture has to come before that.
fn is_at_rest(world: &mut World) -> bool {
    let mut view = world.query_filtered::<&Rest, With<View>>();
    view.single(world).unwrap().frame >= STILL / 2
}

/// Puts the camera somewhere, and ends its way to anywhere else.
fn put_camera(world: &mut World, eye: Transform) {
    *world.resource_mut::<Pilot>() = Pilot::default();
    let mut view = world.query_filtered::<&mut Transform, With<View>>();
    *view.single_mut(world).unwrap() = eye;
}

/// Takes a picture of the view.
fn take_picture(stage: &mut Stage) -> Image {
    let world = stage.world();
    let mut view = world.query_filtered::<&RenderTarget, With<View>>();
    let RenderTarget::Image(image) = view.single(world).unwrap().clone() else {
        panic!("the view is not an image");
    };
    world.spawn(Screenshot::image(image.handle)).observe(
        |shot: On<ScreenshotCaptured>, mut commands: Commands| {
            commands.insert_resource(Picture(shot.image.clone()));
        },
    );
    run_until(stage, |world| world.contains_resource::<Picture>());
    stage.world().remove_resource::<Picture>().unwrap().0
}

/// Returns a color of a picture as the screen needs it, which its format doesn't tell.
fn color_at(picture: &Image, pixel: UVec2) -> Srgba {
    let bytes = picture.pixel_bytes(pixel.extend(0)).unwrap();
    Srgba::rgb_u8(bytes[0], bytes[1], bytes[2])
}

/// Opens a recording that is not in a file.
fn open(recording: lycan_recording::Recording) -> Stage {
    let mut stage = Stage::new((ViewerPlugin { source: None }, RenderDiagnosticsPlugin));
    let source = Source::Map(PathBuf::new(), Arc::new(recording), MapId::default());
    stage.world().write_message(Open(source));
    stage.resize(VIEW, 1.0);
    stage
}

#[test]
#[ignore = "needs a graphics card"]
fn the_view_still_draws_after_its_size_changed() {
    let mut stage = open(recording(&[
        (0, 0, &[(0, Vec3::ZERO)]),
        (50, 0, &[(0, Vec3::ZERO)]),
    ]));
    run_until(&mut stage, |world| world.contains_resource::<Built>());
    for size in [VIEW / 2, VIEW * 2, VIEW] {
        stage.resize(size, 1.0);
        // An error only arrives with the next update.
        stage.update();
        stage.update();
        let status = stage.world().resource::<Status>();
        assert!(!matches!(status, Status::Problem(_)), "{status:?}");
    }
}

/// Returns whether anything in 3D is drawn.
fn is_drawing(world: &mut World) -> bool {
    let mut view = world.query_filtered::<&Camera, With<View>>();
    view.single(world).unwrap().is_active
}

#[test]
#[ignore = "needs a graphics card"]
fn nothing_is_drawn_while_time_goes_on_until_someone_moves() {
    // Someone stands still for 10 seconds and then walks for as long.
    let people: Vec<_> = (0..400)
        .map(|i: u16| [(0, vec3(f32::from(i.saturating_sub(200)) * 0.05, 0.0, 0.0))])
        .collect();
    let captures: Vec<(u64, u32, &[(i32, Vec3)])> = (0..)
        .zip(&people)
        .map(|(i, people)| (i * 50, 0, &people[..]))
        .collect();
    let mut stage = open(recording(&captures));
    run_until(&mut stage, |world| world.contains_resource::<Built>());
    let go_to = |stage: &mut Stage, moment| {
        stage.world().resource_mut::<Playback>().moment = moment;
        stage.update();
    };
    // The camera goes to everyone first.
    go_to(&mut stage, Duration::ZERO);
    run_until(&mut stage, |world| !is_drawing(world));
    for step in 1..100 {
        go_to(&mut stage, Duration::from_millis(90) * step);
        assert!(!is_drawing(stage.world()), "it draws after step {step}");
    }
    go_to(&mut stage, Duration::from_secs(15));
    assert!(is_drawing(stage.world()));

    // Only people are averaged again, because the voxels would take many more frames.
    for _ in 0..=STILL {
        stage.update();
    }
    assert!(!is_drawing(stage.world()));
}

#[test]
#[ignore = "needs a graphics card"]
fn people_far_away_are_drawn_less_often_than_near_ones() {
    /// Is the time between two frames of a fast screen.
    const FRAME: Duration = Duration::from_millis(5);
    let people: Vec<_> = (0..400)
        .map(|i: u16| [(0, vec3(f32::from(i) * 0.1, 0.0, 0.0))])
        .collect();
    let captures: Vec<(u64, u32, &[(i32, Vec3)])> = (0..)
        .zip(&people)
        .map(|(i, people)| (i * 50, 0, &people[..]))
        .collect();
    let mut stage = open(recording(&captures));
    run_until(&mut stage, |world| world.contains_resource::<Built>());
    run_until(&mut stage, |world| !is_drawing(world));
    let mut count = |distance: f32| {
        let middle = vec3(10.0, 0.0, 0.0);
        let world = stage.world();
        let mut playback = world.resource_mut::<Playback>();
        (playback.moment, playback.is_playing) = (Duration::from_secs(2), true);
        put_camera(
            world,
            Transform::from_translation(middle + Vec3::Z * distance).looking_at(middle, Vec3::Y),
        );
        // The voxels have to be finished first.
        for _ in 0..200 {
            stage.pass(FRAME);
        }
        let frames = (0..400).filter(|_| {
            stage.pass(FRAME);
            is_drawing(stage.world())
        });
        frames.count()
    };
    let (near, far) = (count(10.0), count(400.0));
    assert!(near > 390, "only {near} of 400 frames are drawn");
    // The trail still fades a few times in a second.
    assert!((8..150).contains(&far), "{far} of 400 frames are drawn");
}

#[test]
#[ignore = "needs a graphics card"]
fn the_surface_is_where_the_voxels_are_and_has_the_color_of_much_time() {
    let place = vec3(3.0, 1.0, -2.0);
    // Someone runs past, whose short time gets the first color, and nobody is in the way at the end.
    let people: Vec<_> = (0..=200)
        .map(|i| [(0, place), (1, vec3(i as f32 * 0.4 - 40.0, 1.0, -12.0))])
        .collect();
    let captures: Vec<(u64, u32, &[(i32, Vec3)])> = (0..)
        .zip(&people)
        .map(|(i, people)| (i * 50, 0, &people[..]))
        .chain([(20_000, 0, &[][..])])
        .collect();
    let mut stage = open(recording(&captures));
    run_until(&mut stage, |world| world.contains_resource::<Built>());

    // The camera goes to everything first, and must not do that after it was put somewhere.
    run_until(&mut stage, is_at_rest);
    stage.world().resource_mut::<Playback>().moment = Duration::from_secs(20);
    let eye = Transform::from_translation(place + vec3(1.0, 1.0, 3.0)).looking_at(place, Vec3::Y);
    let world = stage.world();
    put_camera(world, eye);
    stage.update();
    run_until(&mut stage, is_at_rest);
    let picture = take_picture(&mut stage);

    let world = stage.world();
    let mut view = world.query_filtered::<(&Camera, &GlobalTransform, &Rays), With<View>>();
    let (camera, transform, rays) = view.single(world).unwrap();
    let voxels = world.resource::<Built>().voxels.read().unwrap();
    let back = colors::color(colors::NIGHT).to_srgba();
    let is_drawn = |pixel: UVec2| {
        let color = color_at(&picture, pixel);
        (color.to_vec3() - back.to_vec3()).length() > 0.05
    };
    let is_hit = |pixel: UVec2| {
        let ray = camera.viewport_to_world(transform, pixel.as_vec2() + 0.5);
        let ray = ray.unwrap();
        voxels.hit(ray.origin, *ray.direction, rays.least).is_some()
    };
    let size = picture.size();
    let pixels = (0..size.y)
        .step_by(4)
        .flat_map(|y| (0..size.x).step_by(4).map(move |x| uvec2(x, y)));
    let pixels: Vec<UVec2> = pixels.collect();
    let hits = pixels.iter().filter(|pixel| is_hit(**pixel)).count();
    let wrong = pixels
        .iter()
        .filter(|pixel| is_hit(**pixel) != is_drawn(**pixel))
        .count();
    assert!(hits > 200, "only {hits} pixels show the surface");
    // Only pixels at the edge may differ, because the processor doesn't blend between voxels.
    assert!(wrong * 5 < hits, "{wrong} of {hits} pixels are wrong");

    // The place with the most time has the last color of Viridis, which is yellow.
    let middle = camera.world_to_viewport(transform, place).unwrap();
    let middle = middle.as_uvec2();
    let color = color_at(&picture, middle);
    assert!(
        color.red > 2.0 * color.blue && color.green > 2.0 * color.blue,
        "{color:?} is not yellow"
    );
}

#[test]
#[ignore = "needs a graphics card"]
fn the_map_in_2d_adds_up_what_is_above_each_other_and_keeps_its_angle() {
    // A crowd and someone who runs past get the last and the first color, and so nobody else does.
    let (alone, below) = (vec3(4.0, 1.0, 0.0), vec3(-4.0, 1.0, 0.0));
    let up = |meters: f32| below + Vec3::Y * meters;
    let people: Vec<_> = (0..=200)
        .map(|i| {
            let runner = vec3(i as f32 * 0.4 - 40.0, 1.0, -12.0);
            let crowd = (5..60).map(|player| (player, vec3(0.0, 1.0, 9.0)));
            let others = [
                (0, alone),
                (1, below),
                (2, up(5.0)),
                (3, up(10.0)),
                (4, runner),
            ];
            others.into_iter().chain(crowd).collect::<Vec<_>>()
        })
        .collect();
    let captures: Vec<(u64, u32, &[(i32, Vec3)])> = (0..)
        .zip(&people)
        .map(|(i, people)| (i * 50, 0, &people[..]))
        .chain([(20_000, 0, &[][..])])
        .collect();
    let mut stage = open(recording(&captures));
    run_until(&mut stage, |world| world.contains_resource::<Built>());
    run_until(&mut stage, |world| !is_drawing(world));
    stage.world().resource_mut::<Playback>().moment = Duration::from_secs(20);
    let moves = [
        Move::Above,
        Move::Turn(45.0),
        Move::Tilt(30.0),
        Move::Zoom(0.9),
    ];
    for ask in moves {
        stage.world().write_message(ask);
        stage.update();
    }
    run_until(&mut stage, is_at_rest);
    let picture = take_picture(&mut stage);

    let world = stage.world();
    let mut view = world.query_filtered::<(&Camera, &GlobalTransform), With<View>>();
    let (camera, transform) = view.single(world).unwrap();
    assert!(Dimensions::of(camera).is_flat());
    assert!(transform.forward().dot(Vec3::NEG_Y) > 0.9999);
    assert!(transform.up().dot(Vec3::NEG_Z) > 0.9999);
    let on_view = |place| camera.world_to_viewport(transform, place).unwrap();
    // Without perspective, the height of a place doesn't matter.
    assert!(on_view(below).distance(on_view(up(10.0))) < 0.1);
    let [more, less] = [below, alone].map(|place| {
        let color = color_at(&picture, on_view(place).as_uvec2());
        color.red + color.green
    });
    assert!(more > less + 0.05, "{more} is not brighter than {less}");

    // Going back to 3D brings the perspective back.
    stage.world().write_message(Move::Above);
    stage.update();
    run_until(&mut stage, |world| !is_drawing(world));
    let (camera, transform) = view.single(stage.world()).unwrap();
    assert!(!Dimensions::of(camera).is_flat());
    assert!(transform.forward().dot(Vec3::NEG_Y) < 0.9);
}

#[test]
#[ignore = "needs a graphics card"]
fn the_mouse_looks_around_on_the_spot_and_the_wheel_only_changes_the_speed() {
    let mut stage = open_with_someone_at(Vec3::ZERO);
    run_until(&mut stage, is_at_rest);
    let mut view = stage.world().query_filtered::<&Transform, With<View>>();
    let before = *view.single(stage.world()).unwrap();

    let place = vec2(20.0, 20.0);
    let world = stage.world();
    world.write_message(Touch::Press { place, picks: true });
    world.write_message(Touch::Move(place + Vec2::X * 10.0));
    world.write_message(Touch::Turn(vec2(200.0, 0.0)));
    world.write_message(Touch::Release(Selection::Replace));
    world.write_message(Touch::Scroll { place, by: 60.0 });
    stage.update();
    let after = *view.single(stage.world()).unwrap();
    assert_eq!(after.translation, before.translation);
    assert!(after.forward().dot(*before.right()) > 0.1);
    let status = stage.world().resource::<Status>();
    assert!(matches!(status, Status::Speed(speed) if *speed > 25.0));

    // Nothing may move the camera on, or the view would never rest.
    run_until(&mut stage, is_at_rest);
    assert_eq!(*view.single(stage.world()).unwrap(), after);
}

#[test]
#[ignore = "needs a graphics card"]
fn held_keys_move_the_camera_out_of_eyes_until_they_are_released() {
    let place = vec3(3.0, 1.0, -2.0);
    let mut stage = open_with_someone_at(place);
    run_until(&mut stage, is_at_rest);
    stage.world().resource_mut::<Playback>().moment = Duration::from_secs(5);
    stage.world().resource_mut::<Chosen>().pick(PlayerId::YOU);
    stage.world().resource_mut::<Settings>().viewpoint = Viewpoint::Eyes;
    stage.update();
    stage.update();
    let mut view = stage.world().query_filtered::<&Transform, With<View>>();
    let eyes = *view.single(stage.world()).unwrap();
    assert!(eyes.translation.distance(place + Vec3::Y * EYES) < 0.01);

    stage.world().insert_resource(Drive {
        way: Vec2::Y,
        is_fast: false,
    });
    for _ in 0..20 {
        stage.pass(Duration::from_millis(5));
    }
    let moved = *view.single(stage.world()).unwrap();
    let way = moved.translation - eyes.translation;
    assert!(way.dot(*eyes.forward()) > 0.1, "it moved by {way}");
    assert!(
        way.length() < 5.0 && way.y.abs() < 0.01,
        "it moved by {way}"
    );
    assert_eq!(moved.rotation, eyes.rotation);
    let settings = stage.world().resource::<Settings>();
    assert_eq!(settings.viewpoint, Viewpoint::Free);

    stage.world().insert_resource(Drive::default());
    stage.pass(Duration::from_millis(5));
    assert_eq!(*view.single(stage.world()).unwrap(), moved);
}

#[test]
#[ignore = "needs a graphics card"]
fn someone_in_front_of_the_fog_hides_it() {
    let place = Vec3::Y;
    let front = [(2, vec3(0.0, 0.2, 3.0))];
    // Someone stands behind for long, someone runs past, and a third one comes to the front later.
    let people: Vec<_> = (0..=200)
        .map(|i| [(0, place), (1, vec3(i as f32 * 0.4 - 40.0, 1.0, -12.0))])
        .collect();
    let captures: Vec<(u64, u32, &[(i32, Vec3)])> = (0..)
        .zip(&people)
        .map(|(i, people)| (i * 50, 0, &people[..]))
        .chain([
            (20_000, 0, &front[..]),
            (20_050, 0, &front[..]),
            (30_000, 0, &[][..]),
        ])
        .collect();
    let mut stage = open(recording(&captures));
    stage.world().resource_mut::<Settings>().look = Look::Fog;
    run_until(&mut stage, |world| world.contains_resource::<Built>());
    run_until(&mut stage, |world| !is_drawing(world));
    // Time is at the feet of whoever stands behind, and the body of the other person is before it.
    let eye = Transform::from_translation(vec3(0.0, 1.0, 9.0)).looking_to(Vec3::NEG_Z, Vec3::Y);
    let world = stage.world();
    put_camera(world, eye);
    let [with, without] = [20_020, 30_000].map(|moment| {
        let moment = Duration::from_millis(moment);
        stage.world().resource_mut::<Playback>().moment = moment;
        stage.update();
        run_until(&mut stage, is_at_rest);
        let picture = take_picture(&mut stage);
        color_at(&picture, picture.size() / 2)
    });
    let yellow = |color: Srgba| color.red.min(color.green) - color.blue;
    assert!(yellow(without) > 0.2, "{without:?} is no fog");
    assert!(yellow(with) < 0.1, "{with:?} is not the figure");
}

/// Opens a recording of someone who stands somewhere for 10 seconds, and is gone 10 seconds later.
fn open_with_someone_at(place: Vec3) -> Stage {
    // Someone runs past in the distance, whose short time gets the first color.
    let people: Vec<_> = (0..=200)
        .map(|i| [(0, place), (1, vec3(i as f32 * 0.4 - 40.0, 1.0, -30.0))])
        .collect();
    let captures: Vec<(u64, u32, &[(i32, Vec3)])> = (0..)
        .zip(&people)
        .map(|(i, people)| (i * 50, 0, &people[..]))
        .chain([(20_000, 0, &[][..])])
        .collect();
    let mut stage = open(recording(&captures));
    stage.world().resource_mut::<Settings>().look = Look::Fog;
    run_until(&mut stage, |world| {
        world.contains_resource::<Built>() && !world.resource::<Reading>().is_going_on()
    });
    run_until(&mut stage, |world| !is_drawing(world));
    stage
}

/// Takes a picture of the view once nothing changes in it any more.
fn take_last_picture(stage: &mut Stage) -> Image {
    // Changes only reach the view after some updates.
    for _ in 0..5 {
        stage.update();
    }
    run_until(stage, |world| !is_drawing(world));
    // Only a view that is drawn can be taken, and people alone don't change the rest.
    stage.world().resource_mut::<Stir>().0 = true;
    take_picture(stage)
}

/// Returns the largest difference between two colors.
fn difference(one: Srgba, other: Srgba) -> f32 {
    (one.to_vec3() - other.to_vec3()).abs().max_element()
}

/// Returns the largest difference between two pictures.
fn largest_difference(one: &Image, other: &Image) -> f32 {
    let size = one.size();
    let pixels = (0..size.y).flat_map(|y| (0..size.x).map(move |x| uvec2(x, y)));
    pixels
        .map(|pixel| difference(color_at(one, pixel), color_at(other, pixel)))
        .fold(0.0, f32::max)
}

#[test]
#[ignore = "needs a graphics card"]
fn the_map_hides_fog_and_lets_people_shine_through_until_it_is_hidden() {
    let mut stage = open_with_someone_at(Vec3::Y);
    // Time is at the feet, and their body is above.
    let eye = Transform::from_translation(vec3(0.0, 1.0, 9.0)).looking_to(Vec3::NEG_Z, Vec3::Y);
    put_camera(stage.world(), eye);
    let mut shoot = |moment, land: Option<Land>, has_map| {
        let world = stage.world();
        world.resource_mut::<Playback>().moment = moment;
        world.resource_mut::<Settings>().has_map = has_map;
        if let Some(land) = land {
            world.insert_resource(land);
        }
        take_last_picture(&mut stage)
    };
    let wall = [(vec3(0.0, 1.0, 5.0), vec3(6.0, 6.0, 1.0), false)];
    let [there, gone] = [7500, 20_000].map(Duration::from_millis);
    let without = shoot(gone, None, true);
    let wall = shoot(gone, Some(Land::of(&wall)), true);
    let person = shoot(there, None, true);
    let hidden = shoot(gone, None, false);

    let middle = |picture: &Image| color_at(picture, picture.size() / 2);
    let yellow = |color: Srgba| color.red.min(color.green) - color.blue;
    assert!(yellow(middle(&without)) > 0.1, "there is no fog");
    assert!(yellow(middle(&wall)) < 0.05, "the wall hides no fog");
    let world = stage.world();
    let mut view = world.query_filtered::<(&Camera, &GlobalTransform), With<View>>();
    let (camera, transform) = view.single(world).unwrap();
    let body = camera.world_to_viewport(transform, Vec3::Y * 1.8);
    let body = |picture: &Image| color_at(picture, body.unwrap().as_uvec2());
    let shine = difference(body(&person), body(&wall));
    assert!(shine > 0.05, "nobody shines through");
    let change = largest_difference(&without, &hidden);
    assert!(change < 0.02, "a hidden map changes a pixel by {change}");
}

#[test]
#[ignore = "needs a graphics card"]
fn every_layer_can_be_hidden_while_the_camera_rests() {
    let mut stage = open_with_someone_at(vec3(0.0, 1.0, 0.0));
    let eye = Transform::from_xyz(0.0, 2.0, 9.0).looking_to(Vec3::NEG_Z, Vec3::Y);
    put_camera(stage.world(), eye);
    let mut shoot = |change: fn(&mut Settings)| {
        change(&mut stage.world().resource_mut::<Settings>());
        take_last_picture(&mut stage)
    };
    let all = shoot(|settings| settings.look = Look::Fog);
    let no_voxels = shoot(|settings| settings.has_voxels = false);
    let nothing = shoot(|settings| (settings.has_people, settings.has_trails) = (false, false));
    let again = shoot(|settings| {
        (
            settings.has_voxels,
            settings.has_people,
            settings.has_trails,
        ) = (true, true, true);
    });
    assert!(largest_difference(&all, &no_voxels) > 0.1, "voxels stay");
    assert!(
        largest_difference(&no_voxels, &nothing) > 0.1,
        "people stay"
    );
    let corner = color_at(&nothing, UVec2::ZERO);
    let size = nothing.size();
    let mut pixels = (0..size.y).flat_map(|y| (0..size.x).map(move |x| uvec2(x, y)));
    let is_empty = pixels.all(|pixel| difference(color_at(&nothing, pixel), corner) < 0.02);
    assert!(is_empty, "something is left");
    let change = largest_difference(&all, &again);
    assert!(change < 0.02, "a pixel changed by {change}");
}

#[test]
#[ignore = "needs a graphics card"]
fn cut_trees_come_and_go_while_the_camera_rests() {
    let mut stage = open_with_someone_at(vec3(0.0, 0.0, 200.0));
    let crown = [(Vec3::ZERO, Vec3::splat(6.0), true)];
    stage.world().insert_resource(Land::of(&crown));
    let eye = Transform::from_xyz(0.0, 0.0, 15.0).looking_to(Vec3::NEG_Z, Vec3::Y);
    put_camera(stage.world(), eye);
    let mut shoot = |cuts_trees| {
        stage.world().resource_mut::<Settings>().cuts_trees = cuts_trees;
        let picture = take_last_picture(&mut stage);
        color_at(&picture, picture.size() / 2)
    };
    let [cut, whole, again] = [true, false, true].map(&mut shoot);
    assert!(difference(cut, whole) > 0.05, "no crown appears");
    assert!(difference(cut, again) < 0.02, "the crown stays");
}

#[test]
#[ignore = "needs a graphics card"]
fn trees_throw_shadows_at_once_when_the_camera_jumps_below_them() {
    let mut stage = open_with_someone_at(vec3(0.0, 0.0, 200.0));
    let ground = (Vec3::ZERO, Vec3::splat(4.0), false);
    // This is between the ground and the sun.
    let crown = (vec3(6.6, 7.5, 0.0), Vec3::splat(5.0), true);
    let light = lycan_map::Light {
        sun: Some([0.661_44, 0.0, 0.75].into()),
        sun_color: [1.0; 3],
        sky_color: [0.2; 3],
        ..default()
    };
    let land = Land::of(&[ground, crown]).lit(light, [0.1; 3]);
    stage.world().insert_resource(land);
    let mut shoot = |height| {
        let eye = Transform::from_xyz(0.0, height, 0.0).looking_to(Vec3::NEG_Y, Vec3::NEG_Z);
        put_camera(stage.world(), eye);
        let picture = take_last_picture(&mut stage);
        // Taking a picture turns the camera on, and only one that rests can jump.
        run_until(&mut stage, |world| !is_drawing(world));
        color_at(&picture, picture.size() / 2)
    };
    // The first one is above the area where one can walk, where all trees are cut.
    let [above, below] = [12.0, 9.0].map(&mut shoot);
    assert!(difference(above, below) > 0.1, "{below:?} is not shady");
}

#[test]
#[ignore = "needs a graphics card"]
fn high_trees_throw_shadows_wherever_the_camera_looks() {
    let sun = vec3(0.661_44, 0.75, 0.0);
    let light = lycan_map::Light {
        sun: Some([0.661_44, 0.0, 0.75].into()),
        sun_color: [1.0; 3],
        sky_color: [0.2; 3],
        ..default()
    };
    let ground = (Vec3::ZERO, Vec3::splat(4.0), false);
    let shoot = |shapes: &[_], tilt: f32| {
        let mut stage = open_with_someone_at(vec3(0.0, 0.0, 200.0));
        let world = stage.world();
        world.insert_resource(Land::of(shapes).lit(light, [0.1; 3]));
        let turn = Quat::from_rotation_z(tilt) * Quat::from_rotation_x(-FRAC_PI_2);
        put_camera(
            world,
            Transform::from_xyz(0.0, 9.0, 0.0).with_rotation(turn),
        );
        let picture = take_last_picture(&mut stage);
        let world = stage.world();
        let mut view = world.query_filtered::<(&Camera, &GlobalTransform), With<View>>();
        let (camera, transform) = view.single(world).unwrap();
        let top = camera.world_to_viewport(transform, Vec3::Y * 2.0);
        color_at(&picture, top.unwrap().as_uvec2())
    };
    let sunny = shoot(&[ground], 0.0);
    let crown = (sun * 150.0, Vec3::splat(12.0), false);
    for tilt in [-0.4, 0.0, 0.4] {
        let shady = shoot(&[ground, crown], tilt);
        let change = difference(sunny, shady);
        assert!(change > 0.1, "there is no shadow with a tilt of {tilt}");
    }
}

#[test]
#[ignore = "needs a graphics card"]
fn the_map_has_the_colors_of_the_game() {
    // These are the light of the pond in the game and its dirt, and what its shaders make of them.
    let light = lycan_map::Light {
        // North is the other way than in the view, and z is up.
        sun: Some([0.661_44, 0.0, 0.75].into()),
        sun_color: [1.5, 1.49, 1.42],
        sky_color: [0.741_62, 0.656_79, 0.855_81],
        exposure: 1.319_508,
        brightness: 1.185,
        saturation: 1.04,
    };
    let dirt = [0.217_09, 0.109_49, 0.033_42];
    let [sunny, shady] = [[183, 123, 53], [131, 72, 19]];
    let ground = (Vec3::ZERO, Vec3::splat(4.0), false);
    // This is beside the camera, and between the ground and the sun.
    let cloud = (vec3(6.6, 7.5, 0.0), Vec3::splat(5.0), false);

    let lands = [
        (Land::of(&[ground]).lit(light, dirt), sunny),
        (Land::of(&[ground, cloud]).lit(light, dirt), shady),
        // In the strongest wind, a plant only has its second color.
        (Land::of(&[ground]).lit(light, [1.0; 3]).windy(dirt), sunny),
    ];
    for (land, expected) in lands {
        let mut stage = open_with_someone_at(vec3(0.0, 0.0, 200.0));
        let world = stage.world();
        world.insert_resource(land);
        let eye = Transform::from_xyz(0.0, 6.0, 0.0).looking_to(Vec3::NEG_Y, Vec3::NEG_Z);
        put_camera(world, eye);
        let picture = take_last_picture(&mut stage);
        let color = color_at(&picture, picture.size() / 2).to_u8_array_no_alpha();
        let is_same = color
            .iter()
            .zip(expected)
            .all(|(one, other)| one.abs_diff(other) <= 2);
        assert!(is_same, "{color:?} is not {expected:?}");
    }
}

#[test]
#[ignore = "needs a graphics card"]
fn water_colors_what_is_below_it() {
    let mut stage = open_with_someone_at(vec3(0.0, 0.0, 200.0));
    let mut shoot = |land: Land| {
        let world = stage.world();
        world.insert_resource(land);
        let eye = Transform::from_xyz(0.0, 15.0, 0.0).looking_to(Vec3::NEG_Y, Vec3::NEG_Z);
        put_camera(world, eye);
        let picture = take_last_picture(&mut stage);
        // The shape is in the middle, and nothing is below the water beside it.
        let middle = picture.size() / 2;
        [middle, uvec2(middle.x, middle.y / 4)].map(|pixel| color_at(&picture, pixel))
    };
    let green = |color: Srgba| color.green - color.red.max(color.blue);
    let bed = Land::of(&[(Vec3::ZERO, Vec3::splat(4.0), false)]);
    let ([dry, _], [wet, beside]) = (shoot(bed), shoot(Land::pond()));
    assert!(green(dry) < 0.05, "the shape is {dry:?} without water");
    assert!(green(wet) > 0.1, "the shape is {wet:?} below water");
    assert!(green(beside) < 0.05, "the water itself is {beside:?}");
}

#[test]
#[ignore = "needs a graphics card"]
fn what_is_hidden_on_the_map_is_not_drawn_and_not_missed() {
    let mut stage = open_with_someone_at(vec3(0.0, 1.0, 20.0));
    // Many small shapes are behind a wall, and some look out beside it.
    let small = (0..400).map(|i| {
        let place = vec3((i % 20) as f32 - 10.0, (i / 20) as f32 - 10.0, -6.0);
        (place, Vec3::splat(0.8), false)
    });
    let wall = (Vec3::ZERO, vec3(18.0, 18.0, 1.0), false);
    let shapes: Vec<_> = small.chain([wall]).collect();
    stage.world().insert_resource(Land::of(&shapes));
    let mut shoot = |is_culled: bool| {
        let world = stage.world();
        let mut maps = world.query_filtered::<Entity, With<MapView>>();
        let map = maps.single(world).unwrap();
        if !is_culled {
            world.entity_mut(map).remove::<OcclusionCulling>();
        }
        // What was hidden in the last frame decides, so the camera has to stay for some.
        let eye = Transform::from_xyz(0.0, 0.0, 15.0).looking_to(Vec3::NEG_Z, Vec3::Y);
        put_camera(world, eye.with_translation(eye.translation + Vec3::X));
        stage.update();
        put_camera(stage.world(), eye);
        let start = Instant::now();
        let picture = take_last_picture(&mut stage);
        let store = stage.world().resource::<DiagnosticsStore>();
        let corners = store.iter().filter(|diagnostic| {
            let path = diagnostic.path().as_str();
            path.contains("main_opaque_pass_3d") && path.ends_with("vertex_shader_invocations")
        });
        // The camera for people has the same path, so only the average tells something.
        let frames = corners.flat_map(|corners| corners.measurements());
        let frames = frames.filter(|frame| frame.time > start);
        let frames: Vec<f64> = frames.map(|frame| frame.value).collect();
        (picture, frames.iter().sum::<f64>() / frames.len() as f64)
    };
    let ((culled, few), (all, many)) = (shoot(true), shoot(false));
    assert!(
        few > 0.0 && few * 2.0 < many,
        "{few} of {many} corners are drawn"
    );
    let back = colors::color(colors::NIGHT).to_srgba();
    let wall = difference(color_at(&all, all.size() / 2), back);
    assert!(wall > 0.05, "there is no wall");
    let change = largest_difference(&culled, &all);
    assert!(change < 0.02, "culling changes a pixel by {change}");
}

#[test]
#[ignore = "needs a graphics card"]
fn the_map_is_only_drawn_again_with_the_focus_while_people_move() {
    let people: Vec<_> = (0..400)
        .map(|i: u16| [(0, vec3(f32::from(i) * 0.02, 0.0, 0.0))])
        .collect();
    let captures: Vec<(u64, u32, &[(i32, Vec3)])> = (0..)
        .zip(&people)
        .map(|(i, people)| (i * 50, 0, &people[..]))
        .collect();
    let mut stage = open(recording(&captures));
    stage.world().resource_mut::<Playback>().moment = Duration::ZERO;
    run_until(&mut stage, |world| world.contains_resource::<Built>());
    run_until(&mut stage, |world| !is_drawing(world));
    let shapes = [(Vec3::ZERO, Vec3::splat(4.0), false)];
    stage.world().insert_resource(Land::of(&shapes));
    let is_map_drawn = |stage: &mut Stage| {
        let world = stage.world();
        let mut maps = world.query_filtered::<&Camera, With<MapView>>();
        maps.single(world).unwrap().is_active
    };
    stage.update();
    stage.update();
    assert!(is_map_drawn(&mut stage), "a new map is not drawn");
    run_until(&mut stage, |world| !is_drawing(world));
    let mut drawn = 0;
    for step in 1..100 {
        stage.world().resource_mut::<Playback>().moment = Duration::from_millis(100) * step;
        stage.update();
        drawn += u32::from(is_drawing(stage.world()));
        assert!(!is_map_drawn(&mut stage), "it is drawn after step {step}");
    }
    assert!(drawn > 50, "people are only drawn in {drawn} frames");

    stage.world().resource_mut::<Motion>().has_focus = true;
    for step in 1..100 {
        stage.update();
        assert!(is_map_drawn(&mut stage), "it is not drawn in frame {step}");
    }
    let mut view = stage.world().query_filtered::<&Rest, With<View>>();
    let frame = view.single(stage.world()).unwrap().frame;
    // These frames only count while the voxels are not drawn.
    assert!(frame > 80, "the voxels are drawn again until frame {frame}");
    stage.world().resource_mut::<Motion>().has_focus = false;
    stage.update();
    assert!(!is_map_drawn(&mut stage), "it goes on without the focus");
}

#[test]
#[ignore = "needs a graphics card"]
fn shadows_are_only_drawn_again_when_they_change() {
    let mut stage = open_with_someone_at(vec3(0.0, 0.0, 200.0));
    let ground = (Vec3::ZERO, Vec3::splat(4.0), false);
    // This is between the ground and the sun, and hidden together with the trees.
    let crown = (vec3(6.6, 7.5, 0.0), Vec3::splat(5.0), true);
    let light = lycan_map::Light {
        sun: Some([0.661_44, 0.0, 0.75].into()),
        sun_color: [1.0; 3],
        sky_color: [0.2; 3],
        ..default()
    };
    let land = Land::of(&[ground, crown]).lit(light, [0.1; 3]);
    stage.world().insert_resource(land);
    stage.world().resource_mut::<Motion>().has_focus = true;
    let eye = Transform::from_xyz(0.0, 12.0, 0.0).looking_to(Vec3::NEG_Y, Vec3::NEG_Z);
    let mut shoot = |cuts_trees, eye| {
        stage.world().resource_mut::<Settings>().cuts_trees = cuts_trees;
        put_camera(stage.world(), eye);
        let mut drawn = 0;
        for _ in 0..60 {
            stage.update();
            let render = stage.app().sub_app_mut(RenderApp).world_mut();
            let mut parts = render.query::<&ViewLightEntities>();
            drawn += parts
                .iter(render)
                .filter(|parts| !parts.lights.is_empty())
                .count();
        }
        let picture = take_picture(&mut stage);
        (color_at(&picture, picture.size() / 2), drawn)
    };
    let (shady, _) = shoot(false, eye);
    let (sunny, once) = shoot(true, eye);
    let (again, twice) = shoot(false, eye);
    let (moved, more) = shoot(false, eye.with_translation(vec3(0.0, 13.0, 0.0)));
    assert!(difference(shady, sunny) > 0.1, "{shady:?} is not {sunny:?}");
    for color in [again, moved] {
        assert!(
            difference(shady, color) < 0.02,
            "{color:?} is not {shady:?}"
        );
    }
    for drawn in [once, twice, more] {
        assert!((1..10).contains(&drawn), "they are drawn {drawn} times");
    }
}
