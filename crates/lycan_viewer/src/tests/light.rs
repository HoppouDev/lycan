//! Checks the light, the shadows and the colors of the map.

use std::f32::consts::FRAC_PI_2;

use bevy::prelude::*;
use lycan_recording::METERS;
use lycan_render::{Cast, Character, Costumes, Land, Repaint, Shadows};

use super::{color_at, difference, draw, light, open_with_someone_at};
use super::{put_camera, take_last_picture, take_picture};
use crate::settings::Settings;
use crate::stage::Stage;
use crate::view::View;

#[test]
#[ignore = "needs a graphics card"]
fn trees_throw_shadows_at_once_when_the_camera_jumps_below_them() {
    let mut stage = open_with_someone_at(vec3(0.0, 0.0, 200.0));
    let ground = (Vec3::ZERO, Vec3::splat(4.0), false);
    // This is between the ground and the sun.
    let crown = (vec3(6.6, 7.5, 0.0), Vec3::splat(5.0), true);
    let land = Land::of(&[ground, crown]).lit(light(), [0.1; 3]);
    stage.world().insert_resource(land);
    let mut shoot = |height| {
        let eye = Transform::from_xyz(0.0, height, 0.0).looking_to(Vec3::NEG_Y, Vec3::NEG_Z);
        put_camera(stage.world(), eye);
        let picture = take_last_picture(&mut stage);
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
    let ground = (Vec3::ZERO, Vec3::splat(4.0), false);
    let shoot = |shapes: &[_], tilt: f32| {
        let mut stage = open_with_someone_at(vec3(0.0, 0.0, 200.0));
        let world = stage.world();
        world.insert_resource(Land::of(shapes).lit(light(), [0.1; 3]));
        world.resource_mut::<Settings>().shadows = Shadows::Whole;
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

/// Returns the color of a rock from so many inches above it, with something as far away toward the sun.
fn rock_below(shadows: Shadows, height: f32, toward_sun: f32) -> Srgba {
    let sun = vec3(0.661_44, 0.75, 0.0);
    let rock = (Vec3::ZERO, Vec3::splat(8.0), false);
    let crown = (sun * toward_sun * METERS, Vec3::splat(24.0), false);
    let mut stage = open_with_someone_at(vec3(0.0, 0.0, 200.0));
    let world = stage.world();
    world.insert_resource(Land::of(&[rock, crown]).lit(light(), [0.1; 3]));
    world.resource_mut::<Settings>().shadows = shadows;
    let eye = Transform::from_xyz(0.0, height * METERS, 0.0);
    put_camera(world, eye.looking_to(Vec3::NEG_Y, Vec3::NEG_Z));
    let picture = take_last_picture(&mut stage);
    color_at(&picture, picture.size() / 2)
}

#[test]
#[ignore = "needs a graphics card"]
fn far_trees_only_throw_shadows_far_away() {
    let [sunny, shady] = [500.0, 5000.0].map(|height| rock_below(Shadows::High, height, 10_400.0));
    assert!(difference(sunny, shady) > 0.1, "{shady:?} is not shady");
    for height in [500.0, 5000.0] {
        let whole = rock_below(Shadows::Whole, height, 10_400.0);
        assert!(difference(whole, shady) < 0.02, "{whole:?} is sunny");
    }
}

#[test]
#[ignore = "needs a graphics card"]
fn nothing_is_shaded_beyond_the_last_part() {
    let [near, far] = [5000.0, 13_000.0].map(|height| rock_below(Shadows::High, height, 3000.0));
    assert!(difference(near, far) > 0.1, "{far:?} is still shady");
}

#[test]
#[ignore = "needs a graphics card"]
fn shadows_of_plants_only_sway_near_the_camera() {
    let mut stage = open_with_someone_at(vec3(0.0, 0.0, 200.0));
    let world = stage.world();
    world.insert_resource(Land::crown().lit(light(), [0.5; 3]));
    let costumes = Costumes::sample();
    world.resource_mut::<Cast>().show(costumes);
    let place = Transform::from_xyz(-10.0, 0.0, 0.0);
    let someone = world.spawn((Character::default(), place)).id();
    let near = Transform::from_xyz(0.0, 3.5, 0.0).looking_to(Vec3::NEG_Y, Vec3::NEG_Z);
    let far = Transform::from_xyz(0.0, 2.0, 60.0).looking_at(Vec3::Y, Vec3::Y);
    let [near, far] = [near, far].map(|eye| {
        put_camera(stage.world(), eye);
        draw(&mut stage, 60);
        let colors = [(); 8].map(|()| {
            for _ in 0..15 {
                // All parts of the shadows are drawn again whenever someone gets that much farther.
                let mut place = stage.world().get_mut::<Transform>(someone).unwrap();
                place.translation.x -= 0.5;
                draw(&mut stage, 1);
            }
            let picture = take_picture(&mut stage);
            color_at(&picture, picture.size() / 2).green
        });
        colors.into_iter().fold(0.0, f32::max) - colors.into_iter().fold(1.0, f32::min)
    });
    assert!(near > 0.1, "the shadow stands still, {near}");
    assert!(far < 0.02, "the far shadow sways, {far}");
}

#[test]
#[ignore = "needs a graphics card"]
fn fur_sways_more_at_its_tips() {
    let [[top, bottom], [pushed_top, pushed_bottom]] = [0.0, 1.0].map(|push| {
        let mut stage = open_with_someone_at(vec3(0.0, 0.0, 200.0));
        let world = stage.world();
        let ball = (Vec3::ZERO, Vec3::splat(4.0), false);
        let land = Land::of(&[ball]).lit(light(), [1.0, 0.0, 0.0]);
        world.insert_resource(land.furry(push));
        put_camera(world, Transform::from_xyz(0.0, 0.0, 12.0));
        let picture = take_last_picture(&mut stage);
        let is_fur = |[x, y]: [u32; 2]| {
            let color = color_at(&picture, uvec2(x, y));
            color.red > 2.0 * color.blue.max(color.green) + 0.1
        };
        let rows = (0..picture.height())
            .filter(|y| (0..picture.width()).any(|x| is_fur([x, *y])))
            .collect::<Vec<_>>();
        [rows[0], rows[rows.len() - 1]].map(|row| row as f32 / picture.height() as f32)
    });
    assert!(top - pushed_top > 0.05, "{top} only moved to {pushed_top}");
    assert!(
        (bottom - pushed_bottom).abs() < 0.01,
        "{bottom} moved to {pushed_bottom}"
    );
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
        exemption: 0.523,
        exposure_exemption: 0.942_148_75,
    };
    let dirt = [0.217_09, 0.109_49, 0.033_42];
    let [sunny, shady] = [[183, 127, 63], [131, 72, 19]];
    let ground = (Vec3::ZERO, Vec3::splat(4.0), false);
    // This is beside the camera, and between the ground and the sun.
    let cloud = (vec3(6.6, 7.5, 0.0), Vec3::splat(5.0), false);

    let lands = [
        (Land::of(&[ground]).lit(light, dirt), sunny),
        (Land::of(&[ground, cloud]).lit(light, dirt), shady),
        // Characters keep about half of their own colors.
        (
            Land::of(&[ground, cloud]).lit(light, dirt).marked(),
            [126, 77, 36],
        ),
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
fn marked_shapes_keep_their_colors_behind_whatever_light_goes_through() {
    // Without any exposure, everything else is black.
    let light = lycan_map::Light {
        exposure: 0.0,
        exemption: 1.0,
        exposure_exemption: 1.0,
        ..light()
    };
    // The shape is so deep in the mist that it hides more than 95% of it.
    let bed = || Land::of(&[(Vec3::Y * -20.0, Vec3::splat(4.0), false)]).lit(light, [1.0; 3]);
    let misty = lycan_map::Air {
        sky_color: Vec3::splat(4.0),
        mist: lycan_map::Mist {
            strength: 100.0,
            tint: Vec3::ONE,
            sun: 0.0,
        },
        ..default()
    };
    let lands = [
        (bed(), false),
        (bed().marked(), true),
        (bed().marked().in_air(&[("clear", misty)]), true),
        (Land::pond().lit(light, [1.0; 3]).marked(), true),
        (Land::window().lit(light, [1.0; 3]).marked(), true),
    ];
    for (number, (land, is_seen)) in lands.into_iter().enumerate() {
        let mut stage = open_with_someone_at(vec3(0.0, 0.0, 200.0));
        let world = stage.world();
        world.insert_resource(land);
        let eye = Transform::from_xyz(0.0, 24.0, 0.0).looking_to(Vec3::NEG_Y, Vec3::NEG_Z);
        put_camera(world, eye);
        let picture = take_last_picture(&mut stage);
        let color = color_at(&picture, picture.size() / 2);
        assert_eq!(color.green > 0.2, is_seen, "map {number} shows {color:?}");
    }
}

#[test]
#[ignore = "needs a graphics card"]
fn a_mirror_shows_the_picture_that_is_in_front() {
    let shoot = |is_covered| {
        let mut stage = open_with_someone_at(vec3(0.0, 0.0, 200.0));
        let world = stage.world();
        world.insert_resource(Land::mirror(is_covered));
        let eye = Transform::from_xyz(0.0, 6.0, 0.0).looking_to(Vec3::NEG_Y, Vec3::NEG_Z);
        put_camera(world, eye);
        let picture = take_last_picture(&mut stage);
        color_at(&picture, picture.size() / 2)
    };
    let [seen, hidden] = [false, true].map(shoot);
    assert!(seen.green > seen.red + 0.3, "the mirror shows {seen:?}");
    assert!(
        hidden.green < 0.1,
        "the picture shines through as {hidden:?}"
    );
}

#[test]
#[ignore = "needs a graphics card"]
fn water_and_glass_color_what_is_below_them() {
    let shoot = |land: Land| {
        let mut stage = open_with_someone_at(vec3(0.0, 0.0, 200.0));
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
    let [dry, _] = shoot(bed);
    assert!(
        green(dry) < 0.05,
        "the shape is {dry:?} without anything above it"
    );
    for land in [Land::pond(), Land::window()] {
        let [below, beside] = shoot(land);
        assert!(green(below) > 0.1, "the shape is {below:?}");
        assert!(green(beside) < 0.1, "what is above it is {beside:?}");
    }
}

#[test]
#[ignore = "needs a graphics card"]
fn thin_things_shade_what_is_close_behind_them() {
    let ground = (Vec3::ZERO, vec3(20.0, 0.1, 20.0), false);
    let disc = (vec3(0.0, 0.09, 0.0), vec3(0.6, 0.01, 0.6), false);
    let sun = lycan_map::Light {
        sun: Some([-0.7, 0.0, 0.7].into()),
        ..light()
    };
    let mut stage = open_with_someone_at(vec3(0.0, 0.0, 200.0));
    let world = stage.world();
    world.insert_resource(Land::of(&[ground, disc]).lit(sun, [0.5; 3]));
    // The light comes from the west, so the shadow only shows east of the disc.
    let eye = Transform::from_xyz(0.32, 3.0, 0.0).looking_to(Vec3::NEG_Y, Vec3::NEG_Z);
    put_camera(world, eye);
    let picture = take_last_picture(&mut stage);
    let world = stage.world();
    let mut view = world.query_filtered::<(&Camera, &GlobalTransform), With<View>>();
    let (camera, transform) = view.single(world).unwrap();
    let brightness = |x: f32, z: f32| {
        let place = vec3(x, 0.05, z);
        let pixel = camera.world_to_viewport(transform, place).unwrap();
        color_at(&picture, pixel.as_uvec2()).green
    };
    let sunny = brightness(0.8, 0.0);
    let shaded = brightness(0.31, 0.0);
    assert!(
        shaded < sunny - 0.1,
        "{shaded} is no shadow next to {sunny}"
    );
    for (x, z) in [
        (-0.4, 0.0),
        (0.45, 0.0),
        (0.32, 0.5),
        (1.2, 0.9),
        (-0.6, -0.9),
    ] {
        let other = brightness(x, z);
        assert!((other - sunny).abs() < 0.02, "{x}, {z} has {other}");
    }
}

#[test]
#[ignore = "needs a graphics card"]
fn other_textures_replace_those_that_are_shown() {
    let mut stage = open_with_someone_at(vec3(0.0, 0.0, 200.0));
    let ground = (Vec3::ZERO, Vec3::splat(4.0), false);
    let land = Land::of(&[ground]).lit(light(), [0.5; 3]).textured();
    stage.world().insert_resource(land);
    let eye = Transform::from_xyz(0.0, 9.0, 0.0).looking_to(Vec3::NEG_Y, Vec3::NEG_Z);
    put_camera(stage.world(), eye);
    let middle = |stage: &mut Stage| {
        let picture = take_last_picture(stage);
        color_at(&picture, picture.size() / 2)
    };
    let gray = middle(&mut stage);
    assert!((gray.red - gray.blue).abs() < 0.02, "it is {gray:?}");
    let red = Repaint::plain([255, 0, 0, 255]);
    stage.world().resource_mut::<Land>().repaint(red);
    let red = middle(&mut stage);
    assert!(red.red > red.blue + 0.2, "it is {red:?}");
}
