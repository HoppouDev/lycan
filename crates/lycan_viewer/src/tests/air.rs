//! Checks what is in the air of the map.

use std::time::Duration;

use bevy::prelude::*;
use lycan_map::{Air, Distance, Light, Mist};
use lycan_recording::METERS;
use lycan_render::Land;

use super::{
    color_at, is_drawing, open_with_someone_at, put_camera, run_until, take_last_picture,
    take_picture,
};
use crate::camera::{Motion, Move};
use crate::playback::Playback;
use crate::settings::{Settings, WeatherChoice};
use crate::stage::Stage;

const BLACK: [f32; 3] = [0.0; 3];

/// Shows a shape with this color 4 m below the camera, in weathers with this air.
fn below(color: [f32; 3], kinds: &[(&str, Air)]) -> Stage {
    let mut stage = open_with_someone_at(vec3(0.0, 0.0, 200.0));
    let world = stage.world();
    let shape = (Vec3::ZERO, Vec3::splat(4.0), false);
    let light = Light {
        sun: Some([0.661_44, 0.0, 0.75].into()),
        ..default()
    };
    world.insert_resource(Land::of(&[shape]).lit(light, color).in_air(kinds));
    let eye = Transform::from_xyz(0.0, 6.0, 0.0).looking_to(Vec3::NEG_Y, Vec3::NEG_Z);
    put_camera(world, eye);
    stage
}

/// Shows rain on water in this light, from 9 m above it.
fn in_rain(light: Vec3) -> Stage {
    let rainy = Air {
        rain: 500.0,
        sky_color: light,
        ..default()
    };
    let mut stage = below(BLACK, &[("rain", rainy)]);
    stage.world().resource_mut::<Motion>().has_focus = true;
    let eye = Transform::from_xyz(0.0, 9.0, 0.0).looking_to(Vec3::X, Vec3::Y);
    put_camera(stage.world(), eye);
    for _ in 0..60 {
        stage.update();
    }
    stage
}

/// Returns the share of the water that has such a color, on average over some moments.
fn share_of_water(stage: &mut Stage, is_wanted: impl Fn(Srgba) -> bool) -> f32 {
    let shares = [(); 4].map(|()| {
        stage.pass(Duration::from_millis(700));
        let picture = take_picture(stage);
        let size = picture.size();
        let below = (size.y / 2..size.y).flat_map(|y| (0..size.x).map(move |x| uvec2(x, y)));
        let wanted = below.filter(|pixel| is_wanted(color_at(&picture, *pixel)));
        wanted.count() as f32 / (size.x * size.y / 2) as f32
    });
    shares.iter().sum::<f32>() / 4.0
}

/// Returns whether a color is what was calculated by hand.
fn is_close(color: Srgba, expected: [u8; 3]) -> bool {
    let color = color.to_u8_array_no_alpha().into_iter();
    color.zip(expected).all(|(a, b)| a.abs_diff(b) <= 3)
}

/// Returns air in which the shape is in the middle of the haze that hides what is far away.
fn hazy() -> Air {
    Air {
        distance: Distance {
            start: 0.0,
            end: 8.0 / METERS,
            falloff: 1.0,
            tint: Vec3::splat(0.5),
        },
        ..default()
    }
}

#[test]
#[ignore = "needs a graphics card"]
fn haze_takes_its_color_from_the_sky_and_does_not_cover_it() {
    let mut stage = below(BLACK, &[("clear", hazy())]);
    let picture = take_last_picture(&mut stage);
    let middle = color_at(&picture, picture.size() / 2);
    assert!(is_close(middle, [0, 125, 0]), "the shape is {middle:?}");
    let sky = color_at(&picture, uvec2(5, 5));
    assert!(is_close(sky, [19, 207, 3]), "the sky is {sky:?}");
}

#[test]
#[ignore = "needs a graphics card"]
fn there_is_no_haze_from_above() {
    let mut stage = below(BLACK, &[("clear", hazy())]);
    run_until(&mut stage, |world| !is_drawing(world));
    stage.world().write_message(Move::Above);
    let picture = take_last_picture(&mut stage);
    let middle = color_at(&picture, picture.size() / 2);
    assert!(middle.green < 0.05, "the shape is {middle:?}");
}

#[test]
#[ignore = "needs a graphics card"]
fn mist_shows_the_light_of_the_sun() {
    let air = Air {
        sun_color: Vec3::Y,
        mist: Mist {
            strength: 1.0,
            tint: Vec3::ONE,
            sun: 300.0,
        },
        ..default()
    };
    let mut stage = below(BLACK, &[("clear", air)]);
    let mut middle = |has_mist| {
        stage.world().resource_mut::<Settings>().has_mist = has_mist;
        let picture = take_last_picture(&mut stage);
        color_at(&picture, picture.size() / 2)
    };
    // Even black shapes shine a little in the sun.
    for (has_mist, expected) in [(false, [0, 5, 0]), (true, [0, 78, 0]), (false, [0, 5, 0])] {
        let color = middle(has_mist);
        assert!(is_close(color, expected), "the shape is {color:?}");
    }
}

#[test]
#[ignore = "needs a graphics card"]
fn another_weather_changes_the_light_without_the_focus() {
    let lit = |sky_color| Air {
        sky_color,
        ..default()
    };
    let kinds = [("clear", lit(Vec3::X)), ("fog", lit(Vec3::Y))];
    let mut stage = below([1.0; 3], &kinds);
    stage.world().resource_mut::<Settings>().weather = WeatherChoice::Clear;
    let middle = |stage: &mut Stage| {
        let picture = take_last_picture(stage);
        color_at(&picture, picture.size() / 2)
    };
    let before = middle(&mut stage);
    assert!(before.red > before.green + 0.2, "the shape is {before:?}");
    stage.world().resource_mut::<Settings>().weather = WeatherChoice::Fog;
    let after = middle(&mut stage);
    assert!(after.green > after.red + 0.2, "the shape is {after:?}");
}

#[test]
#[ignore = "needs a graphics card"]
fn clouds_hide_the_sky_and_far_scenery_but_never_the_map() {
    let air = Air {
        clouds: 50.0,
        cloud_colors: [Vec3::X; 2],
        ..default()
    };
    let mut stage = below(BLACK, &[("clear", air)]);
    let near = (Vec3::ZERO, Vec3::splat(4.0), false);
    let far = (Vec3::X * 1e4, Vec3::splat(1e4), false);
    let land = Land::of(&[near, far]).lit(Light::default(), BLACK);
    let world = stage.world();
    world.insert_resource(land.in_air(&[("clear", air)]));
    let mut middle = |eye: Transform| {
        put_camera(stage.world(), eye);
        let picture = take_last_picture(&mut stage);
        color_at(&picture, picture.size() / 2)
    };
    let eye = Transform::from_xyz(0.0, 6.0, 0.0);
    let sky = middle(eye.looking_to(Vec3::Y, Vec3::NEG_Z));
    assert!(sky.red > 0.5, "the sky is {sky:?}");
    // Clouds are 2.4 km away in this direction, and the shape is behind them.
    let far = middle(eye.looking_to(vec3(0.94, 0.34, 0.0), Vec3::Y));
    assert!(far.red > 0.5, "the far shape is {far:?}");
    for (height, ahead) in [(1500.0, Vec3::NEG_Y), (-6.0, Vec3::Y)] {
        let eye = Transform::from_xyz(0.0, height, 0.0);
        let map = middle(eye.looking_to(ahead, Vec3::NEG_Z));
        assert!(map.red < 0.1, "the map is {map:?} from {height} m");
    }
}

#[test]
#[ignore = "needs a graphics card"]
fn rain_falls_without_being_blended_away() {
    let rainy = Air {
        rain: 500.0,
        ..default()
    };
    let kinds = [("clear", Air::default()), ("rain", rainy)];
    let mut stage = below(BLACK, &kinds);
    // Drops are the only thing with any blue in front of a green sky.
    let mut drops = |weather| {
        let world = stage.world();
        world.resource_mut::<Settings>().weather = weather;
        world.resource_mut::<Motion>().has_focus = true;
        let eye = Transform::from_xyz(0.0, 3.0, 0.0).looking_to(Vec3::X, Vec3::Y);
        put_camera(world, eye);
        for _ in 0..60 {
            stage.update();
        }
        let picture = take_picture(&mut stage);
        let size = picture.size();
        let pixels = (0..size.y / 2).flat_map(|y| (0..size.x).map(move |x| uvec2(x, y)));
        pixels
            .filter(|pixel| color_at(&picture, *pixel).blue > 0.5)
            .count()
    };
    assert_eq!(drops(WeatherChoice::Clear), 0);
    let rain = drops(WeatherChoice::Rain);
    // Hundreds of drops are in front of the camera, and most of them are a few pixels large.
    assert!((1000..100_000).contains(&rain), "{rain} pixels show rain");
}

#[test]
#[ignore = "needs a graphics card"]
fn every_drop_leaves_a_ring_on_water() {
    let mut stage = in_rain(Vec3::X);
    // Only rings have the color of the light, because drops are not lit and splashes are blue.
    let rings = share_of_water(&mut stage, |color| color.red > 0.2 && color.blue < 0.1);
    // About 375 rings of up to 2.6 m are there at once, on a square with a side of 135 m.
    assert!((0.01..0.1).contains(&rings), "rings cover {rings}");
}

#[test]
#[ignore = "needs a graphics card"]
fn splashes_only_show_their_own_pictures() {
    let mut stage = in_rain(Vec3::splat(20.0));
    let splashes = share_of_water(&mut stage, |color| color.blue > color.red + 0.3);
    assert!(splashes > 1e-3, "splashes cover {splashes}");
    // Cells that have no picture are red.
    let empty = share_of_water(&mut stage, |color| color.red > color.blue + 0.1);
    assert!(empty == 0.0, "empty cells cover {empty}");
}

#[test]
#[ignore = "needs a graphics card"]
fn dew_grows_when_rain_ends() {
    let bright = |rain| Air {
        sky_color: Vec3::ONE,
        rain,
        ..default()
    };
    // By the clock of the game, the second one follows the first when the recording begins.
    let kinds = [
        ("rain", bright(500.0)),
        ("clear", bright(0.0)),
        ("fog", bright(0.0)),
    ];
    let mut stage = below([1.0; 3], &kinds);
    let mut middle = |weather| {
        let world = stage.world();
        world.resource_mut::<Settings>().weather = weather;
        world.resource_mut::<Playback>().moment = Duration::from_secs(19);
        let picture = take_last_picture(&mut stage);
        color_at(&picture, picture.size() / 2)
    };
    let before = middle(WeatherChoice::Clear);
    assert!(before.green > 0.5, "the shape is {before:?}");
    let dew = middle(WeatherChoice::Real);
    assert!(dew.red > dew.green + 0.2, "the dew is {dew:?}");
}

#[test]
#[ignore = "needs a graphics card"]
fn nothing_throws_a_shadow_on_mist() {
    let misty = Air {
        sun_color: Vec3::ONE,
        mist: Mist {
            strength: 1.0,
            sun: 40.0,
            tint: Vec3::ONE,
        },
        ..default()
    };
    let mut stage = below(BLACK, &[("clear", misty)]);
    // The shape keeps the sun away from a part of the view, but is above it itself.
    let eye = Transform::from_xyz(-8.0, -9.0, 10.0).looking_to(Vec3::NEG_Z, Vec3::Y);
    put_camera(stage.world(), eye);
    let picture = take_last_picture(&mut stage);
    // Only haze is in the middle row, and not the person.
    let size = picture.size();
    let at = |x| color_at(&picture, uvec2(x, size.y / 2)).red;
    let step = size.x / 16;
    let changes = (step..size.x).map(|x| (at(x) - at(x - step)).abs());
    let change = changes.fold(0.0, f32::max);
    assert!(at(size.x / 2) > 0.2, "there is no mist");
    assert!(change < 0.04, "the mist changes by {change}");
}
