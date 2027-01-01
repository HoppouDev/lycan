//! Measures how long the graphics card takes for voxels and for weather.
//!
//! `cargo bench -p lycan_viewer --bench render` runs it.
//! `RECORDING` can name the file of a recording, which is only read. Without it, people walk
//! around on a map that is made up, which has no weather. `WGPU_ADAPTER_NAME` picks the graphics
//! card.
//!
//! Below each case are the average times of its frames, for the processor and for each pass.

#![forbid(unsafe_code)]

use std::env;
use std::f32::consts::TAU;
use std::path::Path;
use std::time::Duration;

use criterion::measurement::WallTime;
use criterion::{BenchmarkGroup, Criterion, SamplingMode, criterion_group, criterion_main};
use glam::vec3;
use lycan_recording::format::Entry;
use lycan_recording::{Captures, MapId, Recording, Stored, UnixTime};
use lycan_viewer::scene::{Look, Place, Scene, WeatherChoice};

/// Is how many people walk around.
const PEOPLE: u16 = 60;
/// Is how many captures there are, which last an hour.
const CAPTURES: u32 = 4 * 3600;
/// Is the time between two captures in milliseconds.
const BEAT: u64 = 250;
/// Is how many captures someone takes from one place to the next, including a rest there.
const WAY: u32 = 240;
/// Is the part of that time in which they walk.
const WALK: f32 = 0.6;
/// Is how many places there are.
const PLACES: u32 = 40;
/// Is half of the side of the map in units of the game, which are inches.
const MAP: f32 = 5000.0;

/// Returns a number from 0 to 1 that is always the same for the same input.
fn chance(input: u32) -> f32 {
    let mixed = (input ^ (input >> 15)).wrapping_mul(0x2c1b_3c6d);
    let mixed = (mixed ^ (mixed >> 12)).wrapping_mul(0x297a_2d39);
    (mixed ^ (mixed >> 15)) as f32 / u32::MAX as f32
}

/// Returns where someone is at the end of their way with this number.
fn stop(person: u32, way: u32) -> [f32; 2] {
    let place = (chance(person * 7919 + way) * PLACES as f32) as u32;
    // Nobody stands exactly where someone else does.
    let aside = person * 104_729 + way * 13;
    [0, 1].map(|axis| {
        let middle = (chance(place * 2 + axis + 1_000_000) * 2.0 - 1.0) * MAP;
        middle + (chance(aside + axis) - 0.5) * 150.0
    })
}

/// Returns where someone is and looks in a capture.
fn walk(person: u16, capture: u32) -> Entry {
    let player = person.into();
    let person = u32::from(person);
    let time = capture + person * WAY / u32::from(PEOPLE);
    let (way, share) = (time / WAY, (time % WAY) as f32 / WAY as f32 / WALK);
    let (from, to) = (stop(person, way), stop(person, way + 1));
    let share = share.min(1.0);
    // A detour keeps ways from being straight lines.
    let aside = (share * TAU / 2.0).sin() * (chance(person + way * 31) - 0.5) * 0.2;
    let way = [to[0] - from[0], to[1] - from[1]];
    let x = from[0] + way[0] * share - way[1] * aside;
    let y = from[1] + way[1] * share + way[0] * aside;
    let hills = (x / 900.0).sin() * (y / 700.0).cos();
    let yaw = way[1].atan2(way[0]).to_degrees();
    Entry::new(player, vec3(x, y, 200.0 * hills), yaw)
}

/// Makes up a recording of people who walk between places and rest there.
fn made_up() -> Recording {
    let mut captures = Captures::default();
    for capture in 0..CAPTURES {
        let time = UnixTime::from_millis(u64::from(capture) * BEAT);
        let people = (0..PEOPLE).map(|person| walk(person, capture));
        captures.push(time, MapId::default(), people);
    }
    let names = (0..PEOPLE).map(|person| format!("Person {person}"));
    Recording::new(captures, names.collect(), vec!["made up".to_owned()])
}

/// Begins measurements that are short, because frames hardly differ.
fn begin<'a>(criterion: &'a mut Criterion, name: &str) -> BenchmarkGroup<'a, WallTime> {
    let mut group = criterion.benchmark_group(name);
    group
        .sample_size(10)
        .sampling_mode(SamplingMode::Flat)
        .warm_up_time(Duration::from_millis(300))
        .measurement_time(Duration::from_millis(700));
    group
}

fn render(criterion: &mut Criterion) {
    let recording = match env::var_os("RECORDING") {
        Some(path) => Stored::open(Path::new(&path))
            .and_then(|stored| stored.recording())
            .expect("RECORDING should be the file of a recording"),
        None => made_up(),
    };
    let mut scene = Scene::new(recording);
    for look in [Look::Fog, Look::Surface] {
        let mut group = begin(criterion, &format!("{look:?}"));
        for place in [Place::Everything, Place::Far, Place::Near, Place::Eyes] {
            scene.look(look, place);
            group.bench_function(format!("camera moves, {place:?}"), |bencher| {
                bencher.iter_custom(|frames| scene.move_camera(frames as u32));
            });
            println!("{}", scene.costs());
            group.bench_function(format!("map moves, {place:?}"), |bencher| {
                bencher.iter_custom(|frames| scene.move_map(frames as u32));
            });
            println!("{}", scene.costs());
        }
        for place in [Place::Eyes, Place::Near] {
            scene.look(look, place);
            group.bench_function(format!("people walk, {place:?}"), |bencher| {
                bencher.iter_custom(|frames| scene.move_people(frames as u32));
            });
            println!("{}", scene.costs());
        }
        group.bench_function("until it rests, Near", |bencher| {
            bencher.iter_custom(|times| (0..times).map(|_| scene.rest()).sum());
        });
        group.finish();
    }
    let mut group = begin(criterion, "Weather");
    for weather in [
        WeatherChoice::Clear,
        WeatherChoice::Fog,
        WeatherChoice::Rain,
    ] {
        scene.set_weather(weather);
        for place in [Place::Eyes, Place::Sky] {
            scene.look(Look::Surface, place);
            group.bench_function(format!("{weather:?}, {place:?}"), |bencher| {
                bencher.iter_custom(|frames| scene.move_map(frames as u32));
            });
            println!("{}", scene.costs());
        }
    }
    group.finish();
}

criterion_group!(benches, render);
criterion_main!(benches);
