//! Checks on the graphics card that the view shows what was calculated.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bevy::camera::RenderTarget;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};

use crate::camera::{STILL, View};
use crate::playback::Playback;
use crate::render::{Rays, Rest};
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
    let mut view = world.query_filtered::<(&mut Transform, &RenderTarget), With<View>>();
    let (mut transform, target) = view.single_mut(world).unwrap();
    *transform = eye;
    let RenderTarget::Image(image) = target.clone() else {
        panic!("the view is not an image");
    };
    stage.update();
    run_until(&mut stage, is_at_rest);
    stage
        .world()
        .spawn(Screenshot::image(image.handle))
        .observe(|shot: On<ScreenshotCaptured>, mut commands: Commands| {
            commands.insert_resource(Picture(shot.image.clone()));
        });
    run_until(&mut stage, |world| world.contains_resource::<Picture>());

    let world = stage.world();
    let mut view = world.query_filtered::<(&Camera, &GlobalTransform, &Rays), With<View>>();
    let (camera, transform, rays) = view.single(world).unwrap();
    let picture = &world.resource::<Picture>().0;
    let voxels = world.resource::<Built>().voxels.read().unwrap();
    let back = color(crate::colors::NIGHT).to_srgba();
    // The picture has colors as the screen needs them, which its format doesn't tell.
    let color_at = |pixel: UVec2| {
        let bytes = picture.pixel_bytes(pixel.extend(0)).unwrap();
        Srgba::rgb_u8(bytes[0], bytes[1], bytes[2])
    };
    let is_drawn = |pixel: UVec2| {
        let color = color_at(pixel);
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
    let color = color_at(middle);
    assert!(
        color.red > 2.0 * color.blue && color.green > 2.0 * color.blue,
        "{color:?} is not yellow"
    );
}
