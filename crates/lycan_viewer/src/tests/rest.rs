//! Checks that only what changes is drawn again.

use std::time::Duration;

use bevy::pbr::ViewLightEntities;
use bevy::prelude::*;
use bevy::render::RenderApp;
use lycan_map::{Air, Light};
use lycan_recording::samples::recording;
use lycan_render::{CurrentWeather, Land, MapView};

use super::{
    VIEW, color_at, difference, draw, is_drawing, light, open, open_walk, open_with_someone_at,
    put_camera, run_until, take_last_picture, take_picture,
};
use crate::camera::Motion;
use crate::playback::Playback;
use crate::settings::{Resolution, Settings, WeatherChoice};
use crate::stage::Stage;
use crate::status::Status;
use crate::workshop::Built;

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

#[test]
#[ignore = "needs a graphics card"]
fn nothing_is_drawn_while_time_goes_on_until_someone_moves() {
    // Someone stands still for 10 seconds and then walks for as long.
    let people: Vec<_> = (0..400)
        .map(|i: u16| [(0, vec3(f32::from(i.saturating_sub(200)) * 0.05, 0.0, 0.0))])
        .collect();
    let mut stage = open_walk(&people, &[]);
    run_until(&mut stage, |world| world.contains_resource::<Built>());
    let go_to = |stage: &mut Stage, moment| {
        stage.world().resource_mut::<Playback>().moment = moment;
        stage.update();
    };
    go_to(&mut stage, Duration::ZERO);
    // On its way to everyone, the camera may stand still for a moment.
    let eye = Transform::from_xyz(5.0, 10.0, 20.0).looking_at(Vec3::X * 5.0, Vec3::Y);
    put_camera(stage.world(), eye);
    run_until(&mut stage, |world| !is_drawing(world));
    for step in 1..100 {
        go_to(&mut stage, Duration::from_millis(90) * step);
        assert!(!is_drawing(stage.world()), "it draws after step {step}");
    }
    go_to(&mut stage, Duration::from_secs(15));
    assert!(is_drawing(stage.world()));
    // The first trail still waits for its shader.
    run_until(&mut stage, |world| !is_drawing(world));

    // A single picture is enough.
    go_to(&mut stage, Duration::from_secs(16));
    assert!(is_drawing(stage.world()));
    stage.update();
    stage.update();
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
    let mut stage = open_walk(&people, &[]);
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
fn a_map_is_drawn_with_every_refresh_unless_a_setting_or_the_focus_slows_it() {
    let people: Vec<_> = (0..400)
        .map(|i: u16| [(0, vec3(f32::from(i) * 0.02, 0.0, 0.0))])
        .collect();
    let mut stage = open_walk(&people, &[]);
    stage.world().resource_mut::<Playback>().moment = Duration::ZERO;
    run_until(&mut stage, |world| world.contains_resource::<Built>());
    run_until(&mut stage, |world| !is_drawing(world));
    let shapes = [(Vec3::ZERO, Vec3::splat(4.0), false)];
    stage.world().insert_resource(Land::of(&shapes));
    draw(&mut stage, 60);
    let is_map_drawn = |stage: &mut Stage| {
        let world = stage.world();
        let mut maps = world.query_filtered::<&Camera, With<MapView>>();
        maps.single(world).unwrap().is_active
    };
    let nothing: fn(&mut World, f32) = |_, _| ();
    let walk: fn(&mut World, f32) = |world, seconds| {
        world.resource_mut::<Playback>().moment = Duration::from_secs_f32(seconds);
    };
    let fly: fn(&mut World, f32) = |world, seconds| {
        put_camera(world, Transform::from_xyz(seconds, 2.0, 15.0));
    };
    let beats = [
        ("nothing", nothing, false, false, 288),
        ("nothing", nothing, true, false, 60),
        ("someone", walk, true, false, 60),
        ("the camera", fly, true, false, 288),
        ("someone", walk, true, false, 60),
        ("someone", walk, false, true, 30),
        ("the camera", fly, true, true, 30),
    ];
    for (what, change, is_steady, is_calm, expected) in beats {
        stage.world().resource_mut::<Settings>().is_steady = is_steady;
        stage.world().resource_mut::<Motion>().is_calm = is_calm;
        let mut drawn: u32 = 0;
        // This is a screen with 144 Hz.
        for frame in 0..288_u16 {
            let passed = Duration::from_secs(1) / 144;
            change(stage.world(), f32::from(frame) / 144.0);
            stage.pass(passed);
            let is_drawn = is_map_drawn(&mut stage);
            assert_eq!(is_drawn, is_drawing(stage.world()), "both are not together");
            drawn += u32::from(is_drawn);
        }
        assert!(
            drawn.abs_diff(expected) <= 1,
            "it is drawn {drawn} times in 2 s while {what} moves"
        );
    }
}

#[test]
#[ignore = "needs a graphics card"]
fn edges_in_the_dark_are_smooth_while_the_camera_moves() {
    let mut stage = open_with_someone_at(vec3(0.0, 0.0, 200.0));
    let dim = Light {
        sun: None,
        sky_color: [0.05; 3],
        ..light()
    };
    let wall = [(Vec3::ZERO, vec3(8.0, 40.0, 1.0), false)];
    stage
        .world()
        .insert_resource(Land::of(&wall).lit(dim, [0.1; 3]));
    // The camera leans, so the edges of the wall are neither upright nor level.
    let up = vec3(0.1, 1.0, 0.0);
    let mut eye = Transform::from_xyz(0.0, 0.0, 15.0).looking_to(Vec3::NEG_Z, up);
    put_camera(stage.world(), eye);
    draw(&mut stage, 60);
    eye.translation.z = 14.9;
    put_camera(stage.world(), eye);
    let share = smoothness(&take_picture(&mut stage));
    assert!(share > 0.4, "only {share} of the edge is smooth");

    stage.world().resource_mut::<Settings>().has_smooth_edges = false;
    draw(&mut stage, 60);
    eye.translation.z = 15.0;
    put_camera(stage.world(), eye);
    let share = smoothness(&take_picture(&mut stage));
    assert!(share < 0.05, "{share} of the edge is still smooth");
}

/// Returns how much of the left edge of a wall is smooth in a picture.
fn smoothness(picture: &Image) -> f32 {
    let size = picture.size();
    let night = color_at(picture, uvec2(0, size.y / 2));
    let is_smooth = |y: &u32| {
        let mut row = (0..size.x / 2).map(|x| color_at(picture, uvec2(x, *y)));
        let edge = row.find(|color| difference(*color, night) > 0.01);
        let (edge, wall) = (edge.unwrap(), row.nth(1).unwrap());
        let contrast = difference(wall, night);
        assert!((0.1..0.2).contains(&contrast), "the edge has {contrast}");
        difference(edge, wall) > contrast * 0.2
    };
    (0..size.y).filter(is_smooth).count() as f32 / size.y as f32
}

#[test]
#[ignore = "needs a graphics card"]
fn a_picked_weather_shows_at_once() {
    let mut stage = open_with_someone_at(Vec3::ZERO);
    let foggy = Air {
        sky_color: Vec3::ONE,
        ..default()
    };
    let shapes = [(Vec3::ZERO, Vec3::splat(4.0), false)];
    let land = Land::of(&shapes).in_air(&[("clear", Air::default()), ("fog", foggy)]);
    stage.world().insert_resource(land);
    stage.world().resource_mut::<Settings>().weather = WeatherChoice::Clear;
    draw(&mut stage, 60);
    stage.world().resource_mut::<Settings>().weather = WeatherChoice::Fog;
    draw(&mut stage, 1);
    let shown = stage.world().resource::<CurrentWeather>().0;
    assert_eq!((shown.from, shown.to), (1, 1), "another weather shows too");
}

#[test]
#[ignore = "needs a graphics card"]
fn shadows_are_only_drawn_again_when_they_change() {
    let mut stage = open_with_someone_at(vec3(0.0, 0.0, 200.0));
    let ground = (Vec3::ZERO, Vec3::splat(4.0), false);
    // This is between the ground and the sun, and hidden together with the trees.
    let crown = (vec3(6.6, 7.5, 0.0), Vec3::splat(5.0), true);
    let land = Land::of(&[ground, crown]).lit(light(), [0.1; 3]);
    stage.world().insert_resource(land);
    let eye = Transform::from_xyz(0.0, 12.0, 0.0).looking_to(Vec3::NEG_Y, Vec3::NEG_Z);
    let mut shoot = |cuts_trees, eye| {
        stage.world().resource_mut::<Settings>().cuts_trees = cuts_trees;
        put_camera(stage.world(), eye);
        let mut drawn = 0;
        for _ in 0..60 {
            draw(&mut stage, 1);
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

#[test]
#[ignore = "needs a graphics card"]
fn a_view_rests_and_looks_the_same_with_fewer_pixels() {
    let mut stage = open_with_someone_at(vec3(0.0, 1.0, 0.0));
    let eye = Transform::from_xyz(0.0, 2.0, 9.0).looking_to(Vec3::NEG_Z, Vec3::Y);
    put_camera(stage.world(), eye);
    run_until(&mut stage, |world| world.contains_resource::<Built>());
    let wall = [(Vec3::NEG_Z * 4.0, vec3(8.0, 4.0, 1.0), false)];
    // Smooth edges, a map and voxels each lead through other passes.
    for (has_map, has_voxels, has_smooth_edges) in [
        (false, true, true),
        (false, true, false),
        (true, true, true),
        (true, true, false),
        (true, false, false),
    ] {
        let world = stage.world();
        world.insert_resource(match has_map {
            true => Land::of(&wall),
            false => Land::default(),
        });
        let mut settings = world.resource_mut::<Settings>();
        (settings.has_people, settings.has_trails) = (false, false);
        settings.has_voxels = has_voxels;
        settings.has_smooth_edges = has_smooth_edges;
        let pictures = [
            Resolution::Full,
            Resolution::ThreeQuarters,
            Resolution::Half,
        ]
        .map(|resolution| {
            stage.world().resource_mut::<Settings>().resolution = resolution;
            draw(&mut stage, 30);
            let is_resting = !is_drawing(stage.world());
            assert_eq!(is_resting, !has_map, "with {resolution:?}");
            take_last_picture(&mut stage)
        });
        let [full, others @ ..] = &pictures;
        for other in others {
            // Only edges may look different, which are a small part of all pixels.
            let size = full.size();
            let pixels = (0..size.y).flat_map(|y| (0..size.x).map(move |x| uvec2(x, y)));
            let differs =
                |pixel: &UVec2| difference(color_at(full, *pixel), color_at(other, *pixel)) > 0.05;
            let share = pixels.filter(differs).count() as f32 / size.element_product() as f32;
            assert!(share < 0.06, "{share} of the picture is different");
        }
        let corner = color_at(full, UVec2::ONE);
        let middle = (0..VIEW.y).map(|y| color_at(full, uvec2(VIEW.x / 2, y)));
        let most = middle.map(|color| difference(color, corner));
        assert!(most.fold(0.0, f32::max) > 0.05, "there is nothing to see");
    }
}
