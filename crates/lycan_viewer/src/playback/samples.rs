//! Makes up a recording for tests.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use bevy::prelude::*;
use lycan_recording::MapId;
use lycan_recording::samples::recording;

use crate::recording::Opened;

/// Returns a moment in milliseconds, which can have a part of one.
pub(super) fn at(millis: f64) -> Duration {
    Duration::from_secs_f64(millis / 1000.0)
}

/// Returns a recording of two people, of whom the first one walks and the second one leaves.
pub(super) fn open() -> Opened {
    let walk = |i: u64| (0, vec3(i as f32 * 0.1, 0.0, 0.0));
    let still = (1, vec3(5.0, 0.0, 5.0));
    let players: Vec<_> = (0..100)
        .map(|i| match i {
            0..50 => vec![walk(i), still],
            _ => vec![walk(i)],
        })
        .collect();
    let captures = (0..)
        .zip(&players)
        .map(|(i, players)| (7000 + i * 50, 0, &players[..]));
    let recording = Arc::new(recording(&captures.collect::<Vec<_>>()));
    Opened::new(PathBuf::new(), recording, MapId::default()).unwrap()
}
