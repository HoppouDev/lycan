//! Checks how the camera moves.

use std::time::Duration;

use bevy::prelude::*;
use lycan_recording::PlayerId;
use lycan_render::Land;

use super::{draw, is_drawing, open_with_someone_at, put_camera, run_until};
use crate::camera::{Drive, EYES, Middle, Touch};
use crate::people::{Chosen, Selection};
use crate::playback::Playback;
use crate::settings::{Settings, Viewpoint};
use crate::stage::Stage;
use crate::status::Status;
use crate::view::View;

#[test]
#[ignore = "needs a graphics card"]
fn the_mouse_looks_around_on_the_spot_and_the_wheel_only_changes_the_speed() {
    let mut stage = open_with_someone_at(Vec3::ZERO);
    run_until(&mut stage, |world| !is_drawing(world));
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
    run_until(&mut stage, |world| !is_drawing(world));
    assert_eq!(*view.single(stage.world()).unwrap(), after);
}

#[test]
#[ignore = "needs a graphics card"]
fn the_wheel_zooms_to_whoever_is_followed_wherever_the_mouse_is() {
    let person = vec3(3.0, 1.0, -2.0);
    let eyes = person + Vec3::Y * EYES;
    let mut stage = open_with_someone_at(person);
    stage.world().resource_mut::<Playback>().moment = Duration::from_secs(5);
    stage.world().resource_mut::<Chosen>().pick(PlayerId::YOU);
    stage.world().resource_mut::<Settings>().viewpoint = Viewpoint::Follow;
    let pass = |stage: &mut Stage| {
        for _ in 0..200 {
            stage.pass(Duration::from_millis(5));
        }
        let mut view = stage.world().query_filtered::<&Transform, With<View>>();
        view.single(stage.world()).unwrap().translation - eyes
    };
    let mut last = pass(&mut stage);
    for by in [60.0, 60.0, 5000.0, 5000.0, -60.0] {
        let place = vec2(20.0, 20.0);
        stage.world().write_message(Touch::Scroll { place, by });
        let away = pass(&mut stage);
        let turned = away.normalize().distance(last.normalize());
        assert!(turned < 0.01, "from {last} to {away}");
        // Very near them, the wheel stops.
        let is_nearer = away.length() < last.length() - 0.1;
        assert_eq!(is_nearer, by > 0.0 && last.length() > 2.0, "at {away}");
        assert!(away.length() > 0.5, "it stops at {away}");
        last = away;
    }
}

#[test]
#[ignore = "needs a graphics card"]
fn the_middle_is_only_measured_again_after_something_changed() {
    let mut stage = open_with_someone_at(Vec3::ZERO);
    let above = |height| Transform::from_xyz(0.0, height, 0.0).looking_to(Vec3::NEG_Y, Vec3::NEG_Z);
    let measure = |stage: &mut Stage| {
        draw(stage, 60);
        let middle = stage.world().resource_ref::<Middle>();
        (middle.0, middle.last_changed())
    };
    put_camera(stage.world(), above(10.0));
    let (person, then) = measure(&mut stage);
    assert!((7.0..10.0).contains(&person), "{person} is no person");
    assert_eq!(measure(&mut stage), (person, then), "nothing changed");

    stage.world().resource_mut::<Settings>().has_voxels = false;
    let (nothing, _) = measure(&mut stage);
    assert!((person - nothing).abs() > 0.5, "the voxels are still there");
    let ball = (Vec3::ZERO, Vec3::splat(8.0), false);
    stage.world().insert_resource(Land::of(&[ball]));
    let (map, _) = measure(&mut stage);
    assert!((map - 6.0).abs() < 0.1, "the map is {map} away");
    put_camera(stage.world(), above(20.0));
    let (higher, _) = measure(&mut stage);
    assert!((higher - 16.0).abs() < 0.1, "the map is {higher} away");
}

#[test]
#[ignore = "needs a graphics card"]
fn held_keys_move_the_camera_out_of_eyes_until_they_are_released() {
    let place = vec3(3.0, 1.0, -2.0);
    let mut stage = open_with_someone_at(place);
    run_until(&mut stage, |world| !is_drawing(world));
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
