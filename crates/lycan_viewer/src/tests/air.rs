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
use crate::settings::{Settings, WeatherChoice};
use crate::stage::Stage;
use crate::weather::Outlook;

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
    for (has_mist, expected) in [(false, [0, 5, 0]), (true, [0, 73, 0]), (false, [0, 5, 0])] {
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
fn clouds_hide_the_sky_but_never_the_map() {
    let air = Air {
        clouds: 50.0,
        cloud_colors: [Vec3::X; 2],
        ..default()
    };
    let mut stage = below(BLACK, &[("clear", air)]);
    let mut middle = |eye: Transform| {
        put_camera(stage.world(), eye);
        let picture = take_last_picture(&mut stage);
        color_at(&picture, picture.size() / 2)
    };
    let eye = Transform::from_xyz(0.0, 6.0, 0.0);
    let sky = middle(eye.looking_to(Vec3::Y, Vec3::NEG_Z));
    assert!(sky.red > 0.5, "the sky is {sky:?}");
    let eye = Transform::from_xyz(0.0, 1500.0, 0.0);
    let map = middle(eye.looking_to(Vec3::NEG_Y, Vec3::NEG_Z));
    assert!(map.red < 0.1, "the map is {map:?}");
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
        *world.resource_mut::<Outlook>() = Outlook::default();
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
fn dew_grows_when_rain_ends() {
    let bright = |rain| Air {
        sky_color: Vec3::ONE,
        rain,
        ..default()
    };
    let kinds = [("clear", bright(0.0)), ("rain", bright(500.0))];
    let mut stage = below([1.0; 3], &kinds);
    let mut middle = |weather| {
        stage.world().resource_mut::<Settings>().weather = weather;
        stage.update();
        stage.pass(Duration::from_secs(40));
        let picture = take_last_picture(&mut stage);
        color_at(&picture, picture.size() / 2)
    };
    let before = middle(WeatherChoice::Clear);
    assert!(before.green > 0.5, "the shape is {before:?}");
    middle(WeatherChoice::Rain);
    let dew = middle(WeatherChoice::Clear);
    assert!(dew.red > dew.green + 0.2, "the dew is {dew:?}");
}

#[test]
#[ignore = "needs a graphics card"]
fn shafts_of_light_hold_still() {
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
    stage.world().resource_mut::<Settings>().has_mist = true;
    // The shadow of the shape crosses the view, but the shape itself is above it.
    let eye = Transform::from_xyz(-8.0, -9.0, 10.0).looking_to(Vec3::NEG_Z, Vec3::Y);
    put_camera(stage.world(), eye);
    run_until(&mut stage, |world| !is_drawing(world));
    stage.world().resource_mut::<Motion>().has_focus = true;
    for _ in 0..40 {
        stage.update();
    }
    // Only haze is in the middle row, and not the person.
    let rows = [(); 4].map(|()| {
        let picture = take_picture(&mut stage);
        let size = picture.size();
        let row = (0..size.x).map(|x| color_at(&picture, uvec2(x, size.y / 2)).red);
        row.collect::<Vec<_>>()
    });
    let brightest = rows[0].iter().copied().fold(0.0, f32::max);
    let darkest = rows[0].iter().copied().fold(1.0, f32::min);
    assert!(brightest - darkest > 0.2, "{darkest} to {brightest}");
    for next in &rows[1..] {
        let changes = rows[0].iter().zip(next).map(|(a, b)| (a - b).abs());
        let change = changes.fold(0.0, f32::max);
        assert!(change < 0.01, "the haze changes by {change}");
    }
}
