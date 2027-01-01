//! Checks what is in the air of the map.

use std::time::Duration;

use bevy::prelude::*;
use lycan_map::{Air, Distance, Light, Mist};
use lycan_recording::METERS;
use lycan_render::Land;

use super::{color_at, draw, open_with_someone_at, put_camera, take_last_picture, take_picture};
use crate::camera::Move;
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
    let eye = Transform::from_xyz(0.0, 9.0, 0.0).looking_to(Vec3::X, Vec3::Y);
    put_camera(stage.world(), eye);
    draw(&mut stage, 60);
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
            ..default()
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
fn plain_haze_has_its_own_color_and_covers_the_sky() {
    let mut air = hazy();
    air.distance.plain = 1.0;
    air.distance.tint = Vec3::Z * 0.5;
    air.distance.on_sky = 1.0;
    let mut stage = below(BLACK, &[("clear", air)]);
    let picture = take_last_picture(&mut stage);
    for pixel in [picture.size() / 2, uvec2(5, 5)] {
        let color = color_at(&picture, pixel);
        assert!(color.blue > 0.4 && color.green < 0.3, "it is {color:?}");
    }
    // The sun is beside the camera, so the light around it is stronger on one side.
    air.distance.tint = Vec3::ZERO;
    air.sun_color = Vec3::X;
    let mut stage = below(BLACK, &[("clear", air)]);
    let eye = Transform::from_xyz(0.0, 6.0, 0.0);
    let mut red = |ahead: Vec3| {
        put_camera(stage.world(), eye.looking_to(ahead, Vec3::Y));
        let picture = take_last_picture(&mut stage);
        color_at(&picture, picture.size() / 2).red
    };
    let (toward, away) = (red(vec3(0.66, 0.75, 0.0)), red(vec3(-0.66, 0.2, 0.0)));
    assert!(toward > away + 0.3, "{toward} is not brighter than {away}");
}

#[test]
#[ignore = "needs a graphics card"]
fn there_is_no_haze_from_above() {
    let mut stage = below(BLACK, &[("clear", hazy())]);
    draw(&mut stage, 60);
    stage.world().write_message(Move::Above);
    let picture = take_last_picture(&mut stage);
    let middle = color_at(&picture, picture.size() / 2);
    assert!(middle.green < 0.05, "the shape is {middle:?}");
}

#[test]
#[ignore = "needs a graphics card"]
fn nothing_keeps_its_own_color_in_haze() {
    // Without any exposure, only what keeps its own color is not black.
    let light = Light {
        exposure: 0.0,
        exemption: 1.0,
        exposure_exemption: 1.0,
        ..default()
    };
    let green = |end| {
        let mut air = hazy();
        air.distance.end = end;
        let mut stage = below(BLACK, &[("clear", air)]);
        let shape = (Vec3::ZERO, Vec3::splat(4.0), false);
        let land = Land::of(&[shape]).lit(light, [1.0; 3]).marked();
        stage
            .world()
            .insert_resource(land.in_air(&[("clear", air)]));
        let picture = take_last_picture(&mut stage);
        color_at(&picture, picture.size() / 2).green
    };
    let (some, all) = (green(8.0 / METERS), green(3.0 / METERS));
    assert!(some > 0.2 && all < 0.01, "it is {some} and {all}");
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
fn another_weather_changes_the_light() {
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
    // Drops are the only thing with any blue in front of a green sky or a black wall.
    let mut drops = |weather, has_wall| {
        let world = stage.world();
        let wall = (Vec3::X * 1000.0, Vec3::splat(1500.0), false);
        let walls = if has_wall { &[wall][..] } else { &[] };
        let land = Land::of(walls).lit(Light::default(), BLACK).marked();
        world.insert_resource(land.in_air(&kinds));
        world.resource_mut::<Settings>().weather = weather;
        let eye = Transform::from_xyz(0.0, 3.0, 0.0).looking_to(Vec3::X, Vec3::Y);
        put_camera(world, eye);
        draw(&mut stage, 60);
        let picture = take_picture(&mut stage);
        let size = picture.size();
        let pixels = (0..size.y / 2).flat_map(|y| (1..size.x).map(move |x| uvec2(x, y)));
        let blue = |pixel| color_at(&picture, pixel).blue;
        let rain: Vec<_> = pixels.filter(|pixel| blue(*pixel) > 0.5).collect();
        // Blending would make their sides soft.
        let sides = rain.iter().map(|pixel| blue(*pixel - UVec2::X));
        let (soft, sharp): (Vec<_>, Vec<_>) = sides
            .filter(|side| *side <= 0.5)
            .partition(|side| *side > 0.05);
        (
            rain.len(),
            sharp.len() as f32 / (soft.len() + sharp.len()) as f32,
        )
    };
    assert_eq!(drops(WeatherChoice::Clear, false).0, 0);
    for has_wall in [false, true] {
        let (rain, sharp) = drops(WeatherChoice::Rain, has_wall);
        // Hundreds of drops are in front of the camera, and most of them are a few pixels large.
        assert!((1000..100_000).contains(&rain), "{rain} pixels show rain");
        assert!(sharp > 0.25, "{sharp} of the sides are sharp");
    }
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
fn rain_comes_back_after_a_dry_time() {
    let rainy = Air {
        rain: 500.0,
        sky_color: Vec3::X,
        ..default()
    };
    let mut stage = below(BLACK, &[("clear", Air::default()), ("rain", rainy)]);
    let eye = Transform::from_xyz(0.0, 9.0, 0.0).looking_to(Vec3::X, Vec3::Y);
    put_camera(stage.world(), eye);
    let weathers = [
        (WeatherChoice::Rain, 0.01..0.1),
        (WeatherChoice::Clear, 0.0..0.001),
        (WeatherChoice::Rain, 0.01..0.1),
    ];
    for (weather, expected) in weathers {
        stage.world().resource_mut::<Settings>().weather = weather;
        draw(&mut stage, 60);
        let rings = share_of_water(&mut stage, |color| color.red > 0.2 && color.blue < 0.1);
        assert!(
            expected.contains(&rings),
            "rings cover {rings} in {weather:?}"
        );
    }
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

/// Shows mist of this strength below a flat roof, with the sun on the right.
///
/// The roof is this far away toward the sun, and shades everything around `middle`.
fn below_roof(strength: f32, middle: Vec3, toward_sun: f32, size: f32) -> Stage {
    let misty = Air {
        sun_color: Vec3::ONE,
        mist: Mist {
            strength,
            sun: 50.0,
            tint: Vec3::ONE,
        },
        ..default()
    };
    let mut stage = open_with_someone_at(vec3(0.0, 0.0, 200.0));
    let world = stage.world();
    let light = Light {
        sun: Some([0.661_44, 0.0, 0.75].into()),
        ..default()
    };
    let place = middle + vec3(0.661_44, 0.75, 0.0) * toward_sun;
    let land = Land::of(&[(place, vec3(size, 2.0, size), false)]);
    world.insert_resource(land.lit(light, BLACK).in_air(&[("clear", misty)]));
    put_camera(world, Transform::IDENTITY);
    stage
}

#[test]
#[ignore = "needs a graphics card"]
fn mist_shows_the_light_around_it() {
    let misty = Air {
        mist: Mist {
            strength: 1.0,
            tint: Vec3::ONE,
            sun: 0.0,
        },
        ..default()
    };
    let shoot = |is_covered| {
        let mut stage = open_with_someone_at(vec3(0.0, 0.0, 200.0));
        let world = stage.world();
        // A black shape reflects nothing, so all the green is from mist in front of it.
        let land = Land::mirror(is_covered).lit(Light::default(), BLACK);
        world.insert_resource(land.in_air(&[("clear", misty)]));
        let eye = Transform::from_xyz(0.0, 12.0, 0.0).looking_to(Vec3::NEG_Y, Vec3::NEG_Z);
        put_camera(world, eye);
        let picture = take_last_picture(&mut stage);
        color_at(&picture, picture.size() / 2)
    };
    let [lit, dark] = [false, true].map(shoot);
    assert!(lit.green > dark.green + 0.05, "{dark:?} became {lit:?}");
}

#[test]
#[ignore = "needs a graphics card"]
fn shafts_of_light_hold_still() {
    // The edge of the roof is above the camera, so only the right half of the view is sunny.
    let mut stage = below_roof(1.0, Vec3::NEG_X * 1000.0, 100.0, 2000.0);
    draw(&mut stage, 60);
    draw(&mut stage, 40);
    // Only mist is in the middle row.
    let rows = [(); 4].map(|()| {
        let picture = take_picture(&mut stage);
        let size = picture.size();
        let row = (0..size.x).map(|x| color_at(&picture, uvec2(x, size.y / 2)).red);
        row.collect::<Vec<_>>()
    });
    let step = rows[0].len() / 16;
    let steps = rows[0].iter().zip(&rows[0][step..]).map(|(a, b)| b - a);
    let edge = steps.fold(0.0, f32::max);
    assert!(edge > 0.3, "the sharpest edge is {edge}");
    for next in &rows[1..] {
        let changes = rows[0].iter().zip(next).map(|(a, b)| (a - b).abs());
        let change = changes.fold(0.0, f32::max);
        assert!(change < 0.01, "the mist changes by {change}");
    }
}

#[test]
#[ignore = "needs a graphics card"]
fn only_what_the_game_looks_at_throws_a_shadow_on_mist() {
    let light = |ahead: f32, toward_sun: f32, size: f32| {
        let mut stage = below_roof(0.1, Vec3::NEG_Z * ahead, toward_sun, size);
        let picture = take_last_picture(&mut stage);
        LinearRgba::from(color_at(&picture, picture.size() / 2)).red
    };
    let sunny = light(0.0, 100.0, 0.1);
    let shady = light(0.0, 100.0, 220.0);
    assert!(shady < sunny * 0.3, "{sunny} became {shady}");
    // This roof is so high that it only shades mist that is not near.
    let high = light(0.0, 190.0, 220.0);
    assert!(high > sunny * 0.5, "{sunny} became {high}");
}
