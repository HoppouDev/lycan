//! Measures how long the graphics card takes for voxels.
//!
//! `cargo bench -p lycan_viewer --bench render` runs it.
//! `RECORDING` can name the folder of a recording, which is only read. Without it, people walk
//! around on a map that is made up. `WGPU_ADAPTER_NAME` picks the graphics card.
//!
//! Below each case are the average times of its frames, for the processor and for each pass.

#![forbid(unsafe_code)]

use std::env;
use std::f32::consts::TAU;
use std::path::Path;
use std::time::Duration;

use bytemuck::cast;
use criterion::{Criterion, SamplingMode, criterion_group, criterion_main};
use lycan_recording::Recording;
use lycan_recording::format::{Capture, Entry, MARKER};
use lycan_viewer::scene::{Look, Place, Scene};

/// Is how many people walk around.
const PEOPLE: u32 = 60;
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
fn walk(person: u32, capture: u32) -> Entry {
    let time = capture + person * WAY / PEOPLE;
    let (way, share) = (time / WAY, (time % WAY) as f32 / WAY as f32 / WALK);
    let (from, to) = (stop(person, way), stop(person, way + 1));
    let share = share.min(1.0);
    // A detour keeps ways from being straight lines.
    let aside = (share * TAU / 2.0).sin() * (chance(person + way * 31) - 0.5) * 0.2;
    let way = [to[0] - from[0], to[1] - from[1]];
    let x = from[0] + way[0] * share - way[1] * aside;
    let y = from[1] + way[1] * share + way[0] * aside;
    let hills = (x / 900.0).sin() * (y / 700.0).cos();
    Entry {
        player: person as i32,
        x,
        y,
        z: 200.0 * hills,
        r: way[1].atan2(way[0]).to_degrees(),
    }
}

/// Makes up a recording of people who walk between places and rest there.
fn made_up() -> Recording {
    let mut slots = Vec::with_capacity((CAPTURES * (PEOPLE + 1)) as usize);
    for capture in 0..CAPTURES {
        slots.push(cast(Capture {
            marker: MARKER,
            unix_ms: u64::from(capture) * BEAT,
            players: PEOPLE,
            map: 0,
        }));
        slots.extend((0..PEOPLE).map(|person| walk(person, capture)));
    }
    let names = (0..PEOPLE).map(|person| format!("Person {person}"));
    Recording::new(slots, names.collect(), vec!["made up".to_owned()])
        .expect("each capture should have the right number of people")
}

fn render(criterion: &mut Criterion) {
    let recording = match env::var_os("RECORDING") {
        Some(folder) => Recording::open(Path::new(&folder))
            .expect("RECORDING should be the folder of a recording"),
        None => made_up(),
    };
    let mut scene = Scene::new(recording);
    for look in [Look::Fog, Look::Surface] {
        let mut group = criterion.benchmark_group(format!("{look:?}"));
        group
            .sample_size(10)
            .sampling_mode(SamplingMode::Flat)
            .warm_up_time(Duration::from_millis(300))
            .measurement_time(Duration::from_millis(700));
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
        scene.look(look, Place::Near);
        group.bench_function("people move, Near", |bencher| {
            bencher.iter_custom(|frames| scene.move_people(frames as u32));
        });
        println!("{}", scene.costs());
        group.bench_function("until it rests, Near", |bencher| {
            bencher.iter_custom(|times| (0..times).map(|_| scene.rest()).sum());
        });
        group.finish();
    }
}

criterion_group!(benches, render);
criterion_main!(benches);
