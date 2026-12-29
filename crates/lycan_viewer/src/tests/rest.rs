//! Checks that only what changes is drawn again.

use std::time::{Duration, Instant};

use bevy::pbr::ViewLightEntities;
use bevy::prelude::*;
use bevy::render::RenderApp;
use lycan_map::Air;
use lycan_recording::samples::recording;
use lycan_render::{CastView, CurrentWeather, Land, MapView, Rest, STILL};

use super::{
    PATIENCE, VIEW, color_at, difference, is_drawing, light, open, open_walk, open_with_someone_at,
    put_camera, run_until, take_picture,
};
use crate::camera::Motion;
use crate::playback::Playback;
use crate::settings::{Settings, WeatherChoice};
use crate::stage::Stage;
use crate::status::Status;
use crate::view::View;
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
fn the_map_is_only_drawn_again_with_the_focus_while_people_move() {
    let people: Vec<_> = (0..400)
        .map(|i: u16| [(0, vec3(f32::from(i) * 0.02, 0.0, 0.0))])
        .collect();
    let mut stage = open_walk(&people, &[]);
    stage.world().resource_mut::<Playback>().moment = Duration::ZERO;
    run_until(&mut stage, |world| world.contains_resource::<Built>());
    run_until(&mut stage, |world| !is_drawing(world));
    let shapes = [(Vec3::ZERO, Vec3::splat(4.0), false)];
    stage.world().insert_resource(Land::of(&shapes));
    let is_map_drawn = |stage: &mut Stage| {
        let world = stage.world();
        let mut maps = world.query_filtered::<&Camera, (With<MapView>, Without<CastView>)>();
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
    // One more picture is without the shadows of people.
    stage.update();
    stage.update();
    assert!(!is_map_drawn(&mut stage), "it goes on without the focus");
}

#[test]
#[ignore = "needs a graphics card"]
fn another_weather_wakes_a_view_that_rests() {
    let mut stage = open_with_someone_at(Vec3::ZERO);
    let foggy = Air {
        sky_color: Vec3::ONE,
        ..default()
    };
    let shapes = [(Vec3::ZERO, Vec3::splat(4.0), false)];
    let land = Land::of(&shapes).in_air(&[("clear", Air::default()), ("fog", foggy)]);
    stage.world().insert_resource(land);
    stage.world().resource_mut::<Settings>().weather = WeatherChoice::Clear;
    let start = Instant::now();
    while stage.update() {
        assert!(start.elapsed() < PATIENCE, "the view never rests");
    }
    stage.world().resource_mut::<Settings>().weather = WeatherChoice::Fog;
    stage.update();
    assert!(is_drawing(stage.world()), "the view still rests");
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
