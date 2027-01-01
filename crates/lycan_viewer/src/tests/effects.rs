//! Checks that small effects show where and when they should.

use std::f32::consts::PI;
use std::time::Duration;

use bevy::prelude::*;
use lycan_render::{Cast, Costumes, EffectKind, Land, Rocket};

use super::{
    color_at, draw, largest_difference, light, open_with_someone_at, put_camera, take_last_picture,
    take_picture,
};
use crate::figures::wake::Wake;
use crate::playback::Playback;
use crate::recording::Opened;
use crate::settings::Settings;
use crate::stage::Stage;

/// Shows an effect that begins at the middle of the map after 3 seconds, from 5 m to its south.
///
/// A wall of this color hides everything else.
fn stage_with(kind: EffectKind, wall: f32) -> Stage {
    let shape = (Vec3::Z * -3.0, vec3(40.0, 40.0, 0.1), false);
    let land = Land::of(&[shape]).lit(light(), [wall; 3]);
    stage_on(land, kind, Vec3::ZERO)
}

/// Shows an effect that begins on this map after 3 seconds.
fn stage_on(land: Land, kind: EffectKind, place: Vec3) -> Stage {
    let mut stage = open_with_someone_at(vec3(0.0, 0.0, 200.0));
    let world = stage.world();
    world.insert_resource(land);
    let mut settings = world.resource_mut::<Settings>();
    (settings.has_voxels, settings.has_trails) = (false, false);
    world.resource_mut::<Playback>().pause();
    let begin = world.resource::<Opened>().begin.since_epoch() + Duration::from_secs(3);
    world.spawn(Wake::of(begin, kind, place));
    world.resource_mut::<Cast>().show(Costumes::sample());
    let eye = Transform::from_xyz(0.0, 0.5, 5.0);
    put_camera(world, eye.looking_at(Vec3::Y * 0.5, Vec3::Y));
    // All shaders are there after a picture that already has the effect.
    go_to(&mut stage, 3100);
    take_last_picture(&mut stage);
    stage
}

/// Jumps to a time in milliseconds.
fn go_to(stage: &mut Stage, millis: u64) {
    stage.world().resource_mut::<Playback>().moment = Duration::from_millis(millis);
}

/// Returns the middle of everything bright in a picture, and how many pixels that are.
fn bright(picture: &Image) -> (Vec2, usize) {
    let size = picture.size();
    let pixels = (0..size.y).flat_map(|y| (0..size.x).map(move |x| uvec2(x, y)));
    let found: Vec<_> = pixels
        .filter(|pixel| color_at(picture, *pixel).to_vec3().min_element() > 0.3)
        .map(|pixel| pixel.as_vec2())
        .collect();
    let middle = found.iter().sum::<Vec2>() / found.len().max(1) as f32;
    (middle, found.len())
}

#[test]
#[ignore = "needs a graphics card"]
fn a_drop_shows_where_it_flies() {
    let mut stage = stage_with(EffectKind::Burst, 0.0);
    let mut look = |millis| {
        go_to(&mut stage, millis);
        draw(&mut stage, 2);
        bright(&take_picture(&mut stage))
    };
    let (_, none) = look(2900);
    assert_eq!(none, 0, "it is there before it begins");
    let (early, count) = look(3050);
    assert!(count > 20, "only {count} pixels show drops");
    let (late, count) = look(3300);
    assert!(count > 20, "only {count} pixels show drops");
    // They fall by 0.5 * 1000 * t² inches, less than 1 m of which is more than 90 pixels here.
    assert!(late.y > early.y + 60.0, "from {early} to {late}");
    let (_, none) = look(6000);
    assert_eq!(none, 0, "they never end");
}

/// Is a fall into the water to the right, in inches per second.
const DIVE: EffectKind = EffectKind::Dive {
    velocity: vec3(200.0, 0.0, -300.0),
};

#[test]
#[ignore = "needs a graphics card"]
fn a_moment_looks_the_same_after_a_jump() {
    // Particles move in steps of 1/60 s, and this is in the middle of one.
    const LATER: u64 = 3608;
    let mut stage = stage_with(DIVE, 0.0);
    go_to(&mut stage, 2900);
    // No step is as long as another one, like in a program that is busy.
    for millis in (2900..3600).step_by(70) {
        for after in [0, 16, 33, 62] {
            go_to(&mut stage, millis + after);
            draw(&mut stage, 1);
        }
    }
    go_to(&mut stage, LATER);
    draw(&mut stage, 1);
    let played = take_picture(&mut stage);
    assert!(bright(&played).1 > 1000, "nothing is there");
    go_to(&mut stage, 8000);
    draw(&mut stage, 1);
    assert_eq!(bright(&take_picture(&mut stage)).1, 0);
    go_to(&mut stage, LATER);
    draw(&mut stage, 1);
    let change = largest_difference(&played, &take_picture(&mut stage));
    assert!(change < 0.05, "a color changes by {change}");
}

#[test]
#[ignore = "needs a graphics card"]
fn effects_hide_nothing_of_the_map_around_them() {
    let mut stage = stage_with(DIVE, 0.5);
    let mut look = |millis| {
        go_to(&mut stage, millis);
        draw(&mut stage, 2);
        take_picture(&mut stage)
    };
    let (before, during) = (look(2900), look(3200));
    let size = before.size();
    let pixels = (0..size.y).flat_map(|y| (0..size.x).map(move |x| uvec2(x, y)));
    let changes = pixels.map(|pixel| {
        let [before, during] = [&before, &during].map(|picture| color_at(picture, pixel));
        (during.to_vec3() - before.to_vec3()).max_element()
    });
    let changes: Vec<_> = changes.collect();
    assert!(changes.iter().any(|change| *change > 0.1), "nothing shows");
    // All of their pictures are bright, so only a hole in the map would be darker in all colors.
    let darkest = changes.iter().copied().fold(0.0, f32::min);
    assert!(darkest > -0.02, "it gets darker by {darkest}");
}

#[test]
#[ignore = "needs a graphics card"]
fn each_sort_has_its_own_picture() {
    let mut stage = stage_with(DIVE, 0.0);
    // Only from above, the ring is as large as the splash.
    let eye = Transform::from_xyz(0.0, 6.0, 0.0);
    put_camera(stage.world(), eye.looking_at(Vec3::ZERO, Vec3::NEG_Z));
    go_to(&mut stage, 3300);
    draw(&mut stage, 2);
    let picture = take_picture(&mut stage);
    let size = picture.size();
    let pixels = (0..size.y).flat_map(|y| (0..size.x).map(move |x| uvec2(x, y)));
    let colors: Vec<_> = pixels.map(|pixel| color_at(&picture, pixel)).collect();
    let red = colors
        .iter()
        .filter(|color| color.red > color.green + 0.2)
        .count();
    assert!(red > 100, "only {red} pixels show the ring");
    let white = bright(&picture).1;
    assert!(white > 100, "only {white} pixels show splashes and bubbles");
}

#[test]
#[ignore = "needs a graphics card"]
fn bubbles_show_through_water() {
    /// Is the height of the water of the pond, and where its bed is the thickest, in inches.
    const PLACES: [f32; 2] = [4.0 / 0.0254, 0.0];
    // Splashes and rings are gone after a second, and everything is still in the bed after 50 ms.
    let counts = [(PLACES[0], 4200), (PLACES[1], 3050)].map(|(height, millis)| {
        let mut stage = stage_on(Land::pond(), DIVE, Vec3::Z * height);
        let eye = Transform::from_xyz(0.0, 9.0, 0.0);
        put_camera(stage.world(), eye.looking_at(Vec3::ZERO, Vec3::NEG_Z));
        [2900, millis].map(|millis| {
            go_to(&mut stage, millis);
            draw(&mut stage, 2);
            bright(&take_picture(&mut stage)).1
        })
    });
    let [[before, in_water], [_, in_bed]] = counts;
    assert!(in_water > before + 20, "{before} and then {in_water}");
    assert_eq!(in_bed, before, "the bed hides none");
}

/// Returns how many pixels a ball of dust has on a black wall, and how many of a round one of its size that is.
fn dust_after(millis: u64) -> (usize, f32) {
    let mut stage = stage_with(EffectKind::Dust { ahead: Vec3::X }, 0.0);
    // It flies back and up with about 4 m/s.
    let middle = vec3(-0.77, 0.64, 0.0) * 0.0038 * millis as f32;
    let eye = Transform::from_translation(middle + Vec3::Z * 1.8);
    put_camera(stage.world(), eye.looking_at(middle, Vec3::Y));
    go_to(&mut stage, 3000 + millis);
    draw(&mut stage, 2);
    let picture = take_picture(&mut stage);
    let size = picture.size();
    let pixels = (0..size.y).flat_map(|y| (0..size.x).map(move |x| uvec2(x, y)));
    let all: Vec<_> = pixels
        .filter(|pixel| color_at(&picture, *pixel).green > 0.05)
        .collect();
    let low = all.iter().copied().reduce(UVec2::min).unwrap_or_default();
    let high = all.iter().copied().reduce(UVec2::max).unwrap_or_default();
    let round = (high - low + 1).as_vec2().element_product() * PI / 4.0;
    (all.len(), all.len() as f32 / round)
}

#[test]
#[ignore = "needs a graphics card"]
fn slide_balls_fade_with_a_dither() {
    let (count, share) = dust_after(100);
    assert!(
        count > 100 && share > 0.9,
        "{share} of {count} pixels are there at first"
    );
    let (count, share) = dust_after(700);
    assert!(
        count > 20 && share < 0.85,
        "{share} of {count} pixels are left"
    );
}

#[test]
#[ignore = "needs a graphics card"]
fn slide_balls_shade_what_they_touch() {
    let sun = lycan_map::Light {
        sun: Some([-0.7, 0.0, 0.7].into()),
        ..light()
    };
    let ground = (Vec3::ZERO, vec3(20.0, 0.1, 20.0), false);
    let land = Land::of(&[ground]).lit(sun, [0.5; 3]);
    // Right after it began, the ball still touches the ground.
    let dust = EffectKind::Dust { ahead: Vec3::X };
    let mut stage = stage_on(land, dust, Vec3::Z * 0.05 / 0.0254);
    let eye = Transform::from_xyz(0.0, 1.2, 0.0);
    put_camera(stage.world(), eye.looking_at(Vec3::ZERO, Vec3::NEG_Z));
    let mut look = |millis| {
        go_to(&mut stage, millis);
        draw(&mut stage, 2);
        take_picture(&mut stage)
    };
    let (before, during) = (look(2900), look(3030));
    let size = before.size();
    let pixels = (0..size.y).flat_map(|y| (0..size.x).map(move |x| uvec2(x, y)));
    let darker = pixels.filter(|pixel| {
        let [before, during] = [&before, &during].map(|picture| color_at(picture, *pixel).green);
        during < before - 0.1
    });
    let count = darker.count();
    assert!(count > 100, "only {count} pixels are in the shadow");
}

#[test]
#[ignore = "needs a graphics card"]
fn every_dandelion_has_a_top_that_loses_fluff() {
    // It grows 1 m to the south of its top, which is in the middle of the picture.
    let wall = (Vec3::Z * -3.0, vec3(40.0, 40.0, 0.1), false);
    let land = Land::of(&[wall]).lit(light(), [0.0; 3]);
    let land = land.with_dandelion(Vec3::Z);
    let mut stage = stage_on(land, EffectKind::Ripple, Vec3::NEG_Y * 50.0);
    let mut look = |scenery| {
        *stage.world().resource_mut::<Settings>() = Settings {
            has_map: scenery,
            has_voxels: false,
            has_trails: false,
            ..default()
        };
        put_camera(stage.world(), Transform::from_xyz(0.0, 0.0, 5.0));
        draw(&mut stage, 3);
        let picture = take_picture(&mut stage);
        let top = color_at(&picture, picture.size() / 2);
        // Fluff begins 2.2 m above the foot.
        let eye = Transform::from_xyz(0.0, 2.2, 5.0);
        put_camera(stage.world(), eye);
        draw(&mut stage, 3);
        (top, bright(&take_picture(&mut stage)).1)
    };
    let (top, fluff) = look(true);
    assert!(top.blue > 2.0 * top.red, "{top:?} is no top");
    assert!(fluff > 10, "only {fluff} pixels show fluff");
    let (top, fluff) = look(false);
    assert!(top.blue < 1.5 * top.red + 0.1, "{top:?} is still there");
    assert_eq!(fluff, 0, "fluff is there without a map");
}

#[test]
#[ignore = "needs a graphics card"]
fn fireworks_add_their_light_and_color_to_what_is_behind_them() {
    // Each moment has something else to see, which is mostly blue or red.
    let blue = Rocket::Player {
        color: vec3(0.0, 3.285, 24.638),
    };
    let burst = EffectKind::Explosion { rocket: blue };
    let gold = EffectKind::Explosion {
        rocket: Rocket::Raid,
    };
    let trail = EffectKind::Trail {
        rocket: blue,
        way: Vec3::Z * 60.0,
        far: 0.0,
        since: 1.0,
    };
    let sparks = EffectKind::Sparks { way: Vec3::ZERO };
    for (kind, millis, is_blue) in [
        (sparks, 3100, false),
        (EffectKind::Launch, 3050, false),
        (trail, 3300, true),
        (burst, 3200, true),
        (gold, 3200, false),
    ] {
        let mut stage = stage_with(kind, 0.05);
        let mut look = |millis| {
            go_to(&mut stage, millis);
            draw(&mut stage, 2);
            take_picture(&mut stage)
        };
        let (before, shown) = (look(2900), look(millis));
        let size = shown.size();
        let pixels = (0..size.y).flat_map(|y| (0..size.x).map(move |x| uvec2(x, y)));
        let changes = pixels
            .map(|pixel| color_at(&shown, pixel).to_vec3() - color_at(&before, pixel).to_vec3());
        let changes: Vec<Vec3> = changes.collect();
        let darker = changes.iter().filter(|change| change.max_element() < -0.02);
        assert_eq!(darker.count(), 0, "{kind:?} hides something");
        let colored = changes.iter().filter(|change| match is_blue {
            true => change.z > change.x + 0.1,
            false => change.x > change.z + 0.1,
        });
        let count = colored.count();
        assert!(count > 60, "only {count} pixels show {kind:?}");
    }
}

#[test]
#[ignore = "needs a graphics card"]
fn a_new_rank_shows_its_text_until_it_fades() {
    let rocket = Rocket::Rank;
    let mut stage = stage_with(EffectKind::Explosion { rocket }, 0.0);
    // All stars are gone after a second, and the picture of the sample is white.
    let mut count = |millis| {
        go_to(&mut stage, millis);
        draw(&mut stage, 2);
        bright(&take_picture(&mut stage)).1
    };
    let [shown, gone] = [4200, 5050].map(&mut count);
    assert!(shown > 200, "only {shown} pixels show the text");
    assert_eq!(gone, 0);
}
