//! Checks that what people hold is where it belongs.

use std::sync::Arc;
use std::time::Duration;

use bevy::prelude::*;
use lycan_recording::gear::{Fish, Gear, Phase};
use lycan_recording::motion::{Motion, Setting};
use lycan_recording::{METERS, PlayerId, UnixTime};
use lycan_render::{Cast, Costumes, Land};

use super::{color_at, light, open_with_someone_at, put_camera, take_last_picture};
use crate::map::Reading;
use crate::playback::Playback;
use crate::recording::Opened;
use crate::settings::Settings;
use crate::stage::Stage;
use crate::view::View;

/// Opens a recording of someone at the middle of an empty map, who has something at its start.
fn open(gear: Vec<Gear>, is_held: bool) -> Stage {
    let mut stage = open_with_someone_at(Vec3::ZERO);
    let world = stage.world();
    assert!(!world.resource::<Reading>().is_going_on());
    let ground = (Vec3::Y * -2.0, vec3(40.0, 0.1, 40.0), false);
    world.insert_resource(Land::of(&[ground]).lit(light(), [0.5; 3]));
    let mut settings = world.resource_mut::<Settings>();
    (settings.has_voxels, settings.has_trails) = (false, false);
    let opened = world.resource::<Opened>();
    let begin = opened.begin;
    let mut motions = opened.motions();
    let held = Motion::Value {
        name: Arc::from("item_held"),
        value: Setting::Number(is_held.into()),
    };
    motions.add(PlayerId::YOU, UnixTime::default(), vec![held]);
    for gear in gear {
        motions.gear.add(PlayerId::YOU, begin, gear);
    }
    drop(motions);
    // They are only there for the first 10 seconds.
    show(&mut stage, Duration::from_secs(5));
    let world = stage.world();
    world
        .resource_mut::<Cast>()
        .show(Box::new(Costumes::sample()));
    stage
}

/// Shows a moment, at which time stands still.
fn show(stage: &mut Stage, moment: Duration) {
    let mut playback = stage.world().resource_mut::<Playback>();
    playback.pause();
    playback.moment = moment;
}

/// Returns the colors at these places, seen from the south.
fn colors_at<const N: usize>(stage: &mut Stage, places: [Vec3; N]) -> [Srgba; N] {
    let eye = Transform::from_xyz(0.0, 2.0, 12.0);
    put_camera(stage.world(), eye);
    let picture = take_last_picture(stage);
    let world = stage.world();
    let mut view = world.query_filtered::<(&Camera, &GlobalTransform), With<View>>();
    let (camera, transform) = view.single(world).unwrap();
    places.map(|place| {
        let pixel = camera.world_to_viewport(transform, place).unwrap();
        color_at(&picture, pixel.as_uvec2())
    })
}

#[test]
#[ignore = "needs a graphics card"]
fn a_bobber_is_on_the_rod_or_where_it_was_cast() {
    let places = [vec3(1.5, 4.0, 0.0), vec3(-3.0, 2.0, 0.0)];
    let is_red = |color: Srgba| color.red > color.green + 0.3;
    for phase in [Phase::Idle, Phase::Waiting] {
        let is_out = phase != Phase::Idle;
        let place = vec3(-3.0, 0.0, 2.0) / METERS;
        let gear = vec![
            Gear::BobberSkin("upgrades.bobber_1".into()),
            Gear::Bobber(place),
            Gear::Phase(phase),
        ];
        let mut stage = open(gear, true);
        let colors = colors_at(&mut stage, places);
        assert_eq!(colors.map(is_red), [!is_out, is_out], "{colors:?}");
    }
}

#[test]
#[ignore = "needs a graphics card"]
fn a_long_fish_is_larger() {
    let counts = [10.0, 30.0].map(|length| {
        let mut stage = open(vec![Gear::Catch(Some(caught(length, false)))], true);
        put_camera(stage.world(), Transform::from_xyz(0.0, 2.0, 12.0));
        count(&take_last_picture(&mut stage), |color| {
            color.red.min(color.green) > color.blue + 0.3
        })
    });
    let ratio = counts[1] as f32 / counts[0] as f32;
    // It is wider and higher, and a bit nearer.
    let expected = (1.25_f32 / 0.75).powi(2);
    assert!((ratio / expected - 1.0).abs() < 0.15, "{counts:?} pixels");
}

/// Returns a fish of this many centimeters.
fn caught(length: f32, is_shiny: bool) -> Fish {
    Fish {
        kind: "fish_22".into(),
        length,
        is_shiny,
    }
}

#[test]
#[ignore = "needs a graphics card"]
fn a_shiny_fish_shines_at_its_edges() {
    let counts = [false, true].map(|is_shiny| {
        let mut stage = open(vec![Gear::Catch(Some(caught(20.0, is_shiny)))], true);
        // It was caught long enough ago to shine by now.
        show(&mut stage, Duration::from_secs(9));
        // From a corner, it has steep sides.
        let camera = Transform::from_xyz(3.0, 3.0, 5.0);
        put_camera(
            stage.world(),
            camera.looking_at(vec3(0.0, 1.5, 1.0), Vec3::Y),
        );
        count(&take_last_picture(&mut stage), |color| {
            color.blue > 0.8 && color.red < 0.8
        })
    });
    assert!(counts[1] > counts[0] + 100, "{counts:?} pixels");
}

#[test]
#[ignore = "needs a graphics card"]
fn a_shiny_fish_sparkles() {
    let mut stage = open(vec![Gear::Catch(Some(caught(20.0, true)))], true);
    let camera = Transform::from_xyz(1.5, 2.0, 2.5);
    put_camera(
        stage.world(),
        camera.looking_at(vec3(1.5, 2.0, 1.0), Vec3::Y),
    );
    let counts = [6.0, 7.5, 8.0, 8.5, 9.0].map(|moment| {
        show(&mut stage, Duration::from_secs_f32(moment));
        count(&take_last_picture(&mut stage), |color| {
            color.red.min(color.green).min(color.blue) > 0.9
        })
    });
    assert_eq!(counts[0], 0, "it is not revealed yet");
    assert!(counts.iter().any(|count| *count > 10), "{counts:?} pixels");
}

#[test]
#[ignore = "needs a graphics card"]
fn a_shown_fish_is_there_until_it_is_put_away() {
    let mut stage = open(vec![Gear::Shown(Some(caught(20.0, false)))], true);
    let opened = stage.world().resource::<Opened>();
    let end = UnixTime::from_millis(opened.begin.as_millis() + 5000);
    let mut motions = opened.motions();
    motions.gear.add(PlayerId::YOU, end, Gear::Shown(None));
    drop(motions);
    put_camera(stage.world(), Transform::from_xyz(0.0, 2.0, 12.0));
    let is_there = [4.0, 5.5, 7.0].map(|moment| {
        show(&mut stage, Duration::from_secs_f32(moment));
        let yellow = count(&take_last_picture(&mut stage), |color| {
            color.red.min(color.green) > color.blue + 0.3
        });
        yellow > 20
    });
    // Nothing tells that an animation has put it away, so it waits for that.
    assert_eq!(is_there, [true, true, false]);
}

#[test]
#[ignore = "needs a graphics card"]
fn a_bobber_that_waits_makes_rings() {
    let place = vec3(-3.0, 0.0, 0.0) / METERS;
    let pictures = [Phase::Casting, Phase::Waiting].map(|phase| {
        let mut stage = open(vec![Gear::Bobber(place), Gear::Phase(phase)], true);
        // The first ring is halfway out by then.
        show(&mut stage, Duration::from_millis(5300));
        put_camera(
            stage.world(),
            Transform::from_xyz(-3.0, 3.0, 1.0).looking_at(vec3(-3.0, 0.0, 0.0), Vec3::Y),
        );
        take_last_picture(&mut stage)
    });
    let [before, after] = &pictures;
    let size = before.size();
    let pixels = (0..size.y).flat_map(|y| (0..size.x).map(move |x| uvec2(x, y)));
    let changed = pixels.filter(|pixel| {
        let [one, other] = [before, after].map(|picture| color_at(picture, *pixel));
        (one.red - other.red).abs() > 0.02
    });
    assert!(changed.count() > 200);
}

/// Counts the pixels of a picture whose color is like this.
fn count(picture: &Image, is_wanted: impl Fn(Srgba) -> bool) -> usize {
    let size = picture.size();
    let pixels = (0..size.y).flat_map(|y| (0..size.x).map(move |x| uvec2(x, y)));
    let wanted = pixels.filter(|pixel| is_wanted(color_at(picture, *pixel)));
    wanted.count()
}

#[test]
#[ignore = "needs a graphics card"]
fn a_line_hangs_from_the_rod_to_the_bobber() {
    let place = vec3(-3.0, 0.0, 2.0) / METERS;
    let pictures = [Phase::Idle, Phase::Casting].map(|phase| {
        let mut stage = open(vec![Gear::Bobber(place), Gear::Phase(phase)], true);
        put_camera(stage.world(), Transform::from_xyz(0.0, 2.0, 6.0));
        take_last_picture(&mut stage)
    });
    let [without, with] = &pictures;
    let size = with.size();
    let pixels = (0..size.y).flat_map(|y| (0..size.x).map(move |x| uvec2(x, y)));
    let changed = pixels.filter(|pixel| color_at(without, *pixel) != color_at(with, *pixel));
    let count = changed.count();
    assert!(
        (100..10_000).contains(&count),
        "{count} pixels show the line"
    );
}

#[test]
#[ignore = "needs a graphics card"]
fn a_rod_is_in_the_hand_or_on_the_back() {
    let places = [vec3(1.5, 3.0, 0.0), vec3(-1.5, 3.0, 0.0)];
    let is_green = |color: Srgba| color.green > color.red + 0.3;
    for is_held in [true, false] {
        let mut stage = open(vec![Gear::Rod("upgrades.rod_1".into())], is_held);
        let colors = colors_at(&mut stage, places);
        assert_eq!(colors.map(is_green), [is_held, !is_held], "{colors:?}");
    }
    let mut stage = open(vec![Gear::Rod("unknown".into())], true);
    assert_eq!(colors_at(&mut stage, places).map(is_green), [false; 2]);
}
