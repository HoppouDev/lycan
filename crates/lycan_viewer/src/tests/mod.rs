//! Checks on the graphics card that the view shows what was calculated.

mod air;
mod camera;
mod characters;
mod gear;
mod glass;
mod layers;
mod light;
mod objects;
mod prints;
mod rest;
mod voxels;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bevy::camera::RenderTarget;
use bevy::prelude::*;
use bevy::render::diagnostic::RenderDiagnosticsPlugin;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};
use lycan_map::Light;
use lycan_recording::MapId;
use lycan_recording::samples::recording;
use lycan_render::{Land, Look, Rest, STILL};

use crate::camera::{BEAT, Pilot, Stir};
use crate::map::Reading;
use crate::opening::Open;
use crate::settings::Settings;
use crate::stage::Stage;
use crate::view::View;
use crate::viewer::ViewerPlugin;
use crate::workshop::{Built, Source, Workshop};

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

/// Draws a view with a map this many times, which it does on a steady beat.
fn draw(stage: &mut Stage, frames: u32) {
    for _ in 0..frames {
        stage.pass(BEAT);
    }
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
    // A view that waits for its next beat would leave the picture empty.
    if stage.world().resource::<Land>().is_there() {
        draw(stage, 1);
    }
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

/// Opens a recording of people in captures that are 50 ms apart, and of what comes `later`.
fn open_walk<P: AsRef<[(i32, Vec3)]>>(people: &[P], later: &[(u64, u32, &[(i32, Vec3)])]) -> Stage {
    let captures = (0..).zip(people);
    let captures = captures.map(|(i, people)| (i * 50, 0, people.as_ref()));
    let captures: Vec<_> = captures.chain(later.iter().copied()).collect();
    open(recording(&captures))
}

/// Returns a light from the side, without anything that changes colors.
fn light() -> Light {
    Light {
        sun: Some([0.661_44, 0.0, 0.75].into()),
        sun_color: [1.0; 3],
        sky_color: [0.2; 3],
        ..default()
    }
}

/// Returns whether anything in 3D is drawn.
fn is_drawing(world: &mut World) -> bool {
    let mut view = world.query_filtered::<&Camera, With<View>>();
    view.single(world).unwrap().is_active
}

/// Opens a recording of someone who stands somewhere for 10 seconds, and is gone 10 seconds later.
fn open_with_someone_at(place: Vec3) -> Stage {
    // Someone runs past in the distance, whose short time gets the first color.
    let people: Vec<_> = (0..=200)
        .map(|i| [(0, place), (1, vec3(i as f32 * 0.4 - 40.0, 1.0, -30.0))])
        .collect();
    let mut stage = open_walk(&people, &[(20_000, 0, &[][..])]);
    stage.world().resource_mut::<Settings>().look = Look::Fog;
    run_until(&mut stage, |world| {
        world.contains_resource::<Built>() && !world.resource::<Reading>().is_going_on()
    });
    run_until(&mut stage, |world| !is_drawing(world));
    stage
}

/// Returns whether the last frame still needs more of the voxels.
fn are_voxels_missing(world: &mut World) -> bool {
    let mut view = world.query_filtered::<&Rest, With<View>>();
    view.single(world).unwrap().clone().start_over() > STILL
}

/// Takes a picture of the view once nothing changes in it any more.
fn take_last_picture(stage: &mut Stage) -> Image {
    // Changes only reach the view after some updates, and voxels are built again after hiding them.
    for _ in 0..5 {
        stage.update();
    }
    run_until(stage, |world| !world.resource::<Workshop>().is_busy());
    if stage.world().resource::<Land>().is_there() {
        draw(stage, 5);
        // A map never rests, but its voxels do, and they start over whenever a shader comes late.
        let start = Instant::now();
        while are_voxels_missing(stage.world()) {
            assert!(start.elapsed() < PATIENCE, "the voxels are never finished");
            draw(stage, 1);
        }
        // From there, the same number of frames always looks the same.
        draw(stage, 2 * STILL);
        return take_picture(stage);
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
