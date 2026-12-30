//! Checks that glass shows what is behind it like in the game.

use bevy::prelude::*;
use lycan_map::Light;
use lycan_render::Land;

use super::{color_at, difference, open_with_someone_at, put_camera, take_last_picture};

/// Lets glass that blurs completely read the third smaller copy.
const ROUGHNESS: f32 = 9.0 / 49.0;

/// Returns a picture of a map from the south, in light that comes from everywhere.
fn shoot(land: Land) -> Image {
    let light = Light {
        sun_color: [0.0; 3],
        sky_color: [1.0; 3],
        ..super::light()
    };
    let mut stage = open_with_someone_at(vec3(0.0, 0.0, 200.0));
    let world = stage.world();
    world.insert_resource(land.lit(light, [1.0; 3]));
    put_camera(world, Transform::from_xyz(0.0, 0.0, 8.0));
    take_last_picture(&mut stage)
}

/// Returns how many pixels it takes from almost all to almost nothing of a shape in the middle.
fn edge(place: Vec3, size: f32) -> usize {
    let shape = (place, Vec3::splat(size), false);
    let picture = shoot(Land::of(&[shape]).behind_glass(ROUGHNESS));
    let middle = picture.size() / 2;
    let row = (middle.x..picture.width()).map(|x| color_at(&picture, uvec2(x, middle.y)).green);
    let row: Vec<_> = row.collect();
    let [inside, outside] = [row[0], row[row.len() - 1]];
    assert!(inside > outside + 0.3, "nothing is there");
    let is_between = |color: &&f32| {
        let share = (**color - outside) / (inside - outside);
        (0.1..0.9).contains(&share)
    };
    row.iter().filter(is_between).count()
}

#[test]
#[ignore = "needs a graphics card"]
fn rough_glass_only_blurs_what_is_behind_it() {
    // The filter of the game spreads by 1.6 pixels of a copy, whose pixels are 8 wide here, and an edge is 2.56 times that.
    let behind = edge(Vec3::ZERO, 4.0);
    assert!((25..45).contains(&behind), "it is {behind} pixels wide");
    let before = edge(vec3(0.0, 0.0, 5.0), 1.0);
    assert!(before < 4, "it is {before} pixels wide");
}

#[test]
#[ignore = "needs a graphics card"]
fn faces_show_through_glass() {
    let ball = || Land::of(&[(Vec3::ZERO, Vec3::splat(4.0), false)]);
    let [bare, face] = [ball(), ball().face(false)].map(|land| shoot(land.behind_glass(0.0)));
    let size = bare.size();
    let row = (0..size.x).map(|x| uvec2(x, size.y / 2));
    let is_other =
        |pixel: &UVec2| difference(color_at(&bare, *pixel), color_at(&face, *pixel)) > 0.2;
    let changed = row.filter(is_other).count();
    assert!(changed > 20, "only {changed} pixels have a face");
}
