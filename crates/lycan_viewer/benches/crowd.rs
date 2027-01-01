//! Measures how long frames with 60 people take, for the processor and the graphics card.
//!
//! `cargo bench -p lycan_viewer --bench crowd` runs it, and needs the files of the game.
//! `WGPU_ADAPTER_NAME` picks the graphics card, `SIZE` is the size of the window such as
//! `1920x1080`, and `PICTURES` can name a folder that gets a picture of each case.
//!
//! The times of each case are those of the graphics card. Below are those of a usual frame.

#![forbid(unsafe_code)]

mod made_up;

use std::path::{Path, PathBuf};
use std::time::Duration;
use std::{env, fs, process};

use criterion::{Criterion, SamplingMode, criterion_group, criterion_main};
use glam::{UVec2, uvec2};
use lycan_viewer::scene::{CrowdScene, Motion, Quality};

/// Is a window that fills a common screen.
const SIZE: UVec2 = uvec2(2560, 1440);

/// Returns the size of the window that the user wants.
fn size() -> UVec2 {
    let text = env::var("SIZE").ok();
    let sides = text.as_deref().and_then(|text| text.split_once('x'));
    sides.map_or(SIZE, |sides| {
        let [x, y] =
            [sides.0, sides.1].map(|side| side.parse().expect("SIZE should be like 1920x1080"));
        uvec2(x, y)
    })
}

fn measure(criterion: &mut Criterion, path: &Path) {
    let pictures = env::var_os("PICTURES").map(PathBuf::from);
    let mut scene = CrowdScene::open(path, size());
    println!("{}", scene.card());
    for quality in [Quality::Smallest, Quality::Lowest, Quality::Default] {
        let mut group = criterion.benchmark_group(format!("{quality:?}"));
        group
            .sample_size(10)
            .sampling_mode(SamplingMode::Flat)
            .warm_up_time(Duration::from_millis(100))
            .measurement_time(Duration::from_millis(600));
        for (name, camera, has_voxels) in [
            ("camera rests", Motion::Rests, false),
            ("camera turns", Motion::Turns, false),
            ("camera turns, voxels", Motion::Turns, true),
        ] {
            scene.look(quality, camera, has_voxels);
            group.bench_function(name, |bencher| {
                bencher.iter_custom(|frames| scene.play(frames as u32));
            });
            println!("{}", scene.costs());
            if let Some(folder) = &pictures {
                scene.save(folder.join(format!("{quality:?} {name}.png")));
            }
        }
        group.finish();
    }
}

fn crowd(criterion: &mut Criterion) {
    let path = env::temp_dir().join(format!("crowd_{}.lycan", process::id()));
    if made_up::write(&path) {
        measure(criterion, &path);
    } else {
        println!("The map is not on this computer, so there is nothing to measure.");
    }
    // A file that is left over in the temporary folder hurts nobody.
    let _ = fs::remove_file(&path);
}

criterion_group!(benches, crowd);
criterion_main!(benches);
