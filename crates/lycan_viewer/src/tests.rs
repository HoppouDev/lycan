//! Checks on the graphics card that the view shows what was calculated.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bevy::camera::RenderTarget;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};

use crate::camera::{Move, Pilot, STILL, View, is_flat};
use crate::playback::Playback;
use crate::render::{Look, Rays, Rest};
use crate::settings::Settings;
use crate::stage::Stage;
use crate::status::Status;
use crate::viewer::{Open, color};
use crate::volume::{Built, Source};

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
    let mut stage = Stage::new(None, ());
    let source = Source::Map(PathBuf::new(), Arc::new(recording), 0);
    stage.world().write_message(Open(source));
    stage.resize(VIEW, 1.0);
    stage
}

#[test]
#[ignore = "needs a graphics card"]
fn the_view_still_draws_after_its_size_changed() {
    let mut stage = open(crate::steps::tests::recording(&[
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
    let mut stage = open(crate::steps::tests::recording(&captures));
    run_until(&mut stage, |world| world.contains_resource::<Built>());
    let go_to = |stage: &mut Stage, moment| {
        stage.world().resource_mut::<Playback>().moment = moment;
        stage.update();
    };
    // The camera goes to everyone first.
    go_to(&mut stage, 0.0);
    run_until(&mut stage, |world| !is_drawing(world));
    for step in 1..100 {
        go_to(&mut stage, f64::from(step) * 90.0);
        assert!(!is_drawing(stage.world()), "it draws after step {step}");
    }
    go_to(&mut stage, 15_000.0);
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
    let mut stage = open(crate::steps::tests::recording(&captures));
    run_until(&mut stage, |world| world.contains_resource::<Built>());
    run_until(&mut stage, |world| !is_drawing(world));
    let mut count = |distance: f32| {
        let middle = vec3(10.0, 0.0, 0.0);
        let world = stage.world();
        let mut playback = world.resource_mut::<Playback>();
        (playback.moment, playback.is_playing) = (2000.0, true);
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
    // Nobody is there at the end, because their figure would be in the way.
    // Someone runs past in the distance, whose short time gets the first color.
    let people: Vec<_> = (0..=200)
        .map(|i| [(0, place), (1, vec3(i as f32 * 0.4 - 40.0, 1.0, -12.0))])
        .collect();
    let captures: Vec<(u64, u32, &[(i32, Vec3)])> = (0..)
        .zip(&people)
        .map(|(i, people)| (i * 50, 0, &people[..]))
        .chain([(20_000, 0, &[][..])])
        .collect();
    let mut stage = open(crate::steps::tests::recording(&captures));
    run_until(&mut stage, |world| world.contains_resource::<Built>());

    // The camera goes to everything first, and must not do that after it was put somewhere.
    run_until(&mut stage, is_at_rest);
    stage.world().resource_mut::<Playback>().moment = 20_000.0;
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
    let back = color(crate::colors::NIGHT).to_srgba();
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
    // One person has two others 5 and 10 m above, and another one is alone.
    // A crowd and someone who runs past get the last and the first color.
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
    let mut stage = open(crate::steps::tests::recording(&captures));
    run_until(&mut stage, |world| world.contains_resource::<Built>());
    run_until(&mut stage, |world| !is_drawing(world));
    stage.world().resource_mut::<Playback>().moment = 20_000.0;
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
    assert!(is_flat(camera));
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
    assert!(!is_flat(camera));
    assert!(transform.forward().dot(Vec3::NEG_Y) < 0.9);
}

#[test]
#[ignore = "needs a graphics card"]
fn someone_in_front_of_the_fog_hides_it() {
    let place = Vec3::Y;
    let front = [(2, vec3(0.0, 0.2, 3.0))];
    // Someone stands behind for long, and someone else comes to the front at the end.
    // Someone runs past in the distance, whose short time gets the first color.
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
    let mut stage = open(crate::steps::tests::recording(&captures));
    stage.world().resource_mut::<Settings>().look = Look::Fog;
    run_until(&mut stage, |world| world.contains_resource::<Built>());
    run_until(&mut stage, |world| !is_drawing(world));
    // Time is at the feet of whoever stands behind, and the body of the other person is before it.
    let eye = Transform::from_translation(vec3(0.0, 1.0, 9.0)).looking_to(Vec3::NEG_Z, Vec3::Y);
    let world = stage.world();
    put_camera(world, eye);
    let [with, without] = [20_020.0, 30_000.0].map(|moment| {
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
