//! Checks that feet leave hollows in the ground.

use std::time::Duration;

use bevy::prelude::*;
use lycan_recording::METERS;
use lycan_render::Land;

use super::{color_at, difference, open_with_someone_at, put_camera, take_last_picture};
use crate::figures::wake::Wake;
use crate::playback::Playback;
use crate::recording::Opened;
use crate::settings::Settings;

/// Is what a pixel has to differ by, so that something is there.
const VISIBLE: f32 = 0.05;
const SAME: f32 = 0.02;

#[test]
#[ignore = "needs a graphics card"]
fn a_print_is_a_hollow_that_fills_up_from_the_bottom() {
    let mut stage = open_with_someone_at(vec3(0.0, 0.0, 200.0));
    let world = stage.world();
    world.insert_resource(Land::sandy());
    world.resource_mut::<Settings>().has_voxels = false;
    let start = world.resource::<Opened>().begin.since_epoch();
    world.spawn(Wake::of_shoe(start + Duration::from_secs(3), Vec3::ZERO));

    // Returns the ground at a place in inches to the right of the middle, seen from above and `from` there.
    let mut look = |seconds: u64, from: f32, right: f32| {
        let world = stage.world();
        world.resource_mut::<Playback>().moment = Duration::from_secs(3 + seconds);
        let place = Vec3::X * right * METERS;
        let eye = Transform::from_translation(place + vec3(from, 60.0, 0.0) * METERS);
        put_camera(world, eye.looking_at(place, Vec3::NEG_Z));
        let picture = take_last_picture(&mut stage);
        color_at(&picture, picture.size() / 2)
    };
    let mut is_there = |seconds, from, right| {
        let ground = look(seconds, from, 20.0);
        let change = difference(look(seconds, from, right), ground);
        assert!(
            !(SAME..VISIBLE).contains(&change),
            "{change} at {right} inches after {seconds} s is neither"
        );
        change >= VISIBLE
    };
    // Its bowl has a radius of 3.5 inches, and reaches 0.8 of its depth at 1.5 inches.
    assert!(is_there(1, 0.0, 0.0) && is_there(1, 0.0, 2.9));
    assert!(!is_there(1, 0.0, 4.5), "it is too large");
    assert!(!is_there(9, 0.0, 0.0), "its bottom should be filled");
    assert!(is_there(9, 0.0, 3.3), "its edge should be left");
    assert!(!is_there(13, 0.0, 0.0) && !is_there(13, 0.0, 3.3));
    // What is filled at the bottom moves away from whoever looks into it from the side.
    let [near, far] = [1.6, -1.6].map(|right| is_there(6, 60.0, right));
    assert!(near != far, "it is flat");
}
