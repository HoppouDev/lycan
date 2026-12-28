//! Checks how the camera moves.

use std::time::Duration;

use bevy::prelude::*;
use lycan_recording::PlayerId;

use super::{is_at_rest, open_with_someone_at, run_until};
use crate::camera::{Drive, EYES, Touch};
use crate::people::{Chosen, Selection};
use crate::playback::Playback;
use crate::settings::{Settings, Viewpoint};
use crate::status::Status;
use crate::view::View;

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
