//! Lets fishing lines hang between rods and bobbers.

use std::f32::consts::TAU;
use std::iter;
use std::time::Duration;

use bevy::prelude::*;

use super::gear::{away, curve};
use crate::recording::Kit;

/// Is how many parts a line has, which is enough to look round.
const PARTS: usize = 24;
/// Is after how much time nothing before it can be seen in a line anymore.
const MEMORY: Duration = Duration::from_millis(1500);
/// Is a frame of the game, by which it measures how fast a bobber moves.
const FRAME: Duration = Duration::from_micros(16_667);

/// Is how much a line sags because of how its bobber moved.
#[derive(Debug, Default)]
struct Sag {
    /// Is how much the height of the rod over the bobber counts.
    height: Damped,
    /// Is how fast the bobber rises.
    rise: Damped,
}

/// Is a number that follows another one smoothly.
#[derive(Debug, Default)]
struct Damped {
    value: f32,
    speed: f32,
}

impl Damped {
    /// Goes on for a frame, and would take about this many seconds in all.
    fn follow(&mut self, target: f32, seconds: f32) {
        let time = FRAME.as_secs_f32();
        let rate = TAU / seconds;
        let from = self.value - target;
        let speed = self.speed + rate * from;
        let left = (-rate * time).exp();
        let to = (from + speed * time) * left;
        self.value = target + to;
        self.speed = speed * left - rate * to;
    }
}

/// Returns the points of a line from the tip of a rod, seen from there, unless the bobber is at the rod.
pub(super) fn points(kit: &Kit, now: Duration, tip: Vec3) -> Option<Vec<Vec3>> {
    let to = away(kit, now, tip)? - tip;
    let sag = sag(kit, now, tip);
    let depth = (-to.z).max(0.0) * 0.02 * sag.height.value + sag.rise.value;
    let points = (0..=PARTS).map(|part| {
        let share = part as f32 / PARTS as f32;
        // These are the heights and slopes of the curve in the game.
        let slack = 10.0 * (curve(share, [1.0, 1.0], [-2.0145, 2.163]) - 1.0);
        to * share + Vec3::Z * slack * depth
    });
    Some(points.collect())
}

/// Follows the bobber through the last frames, because only its places are recorded.
fn sag(kit: &Kit, now: Duration, tip: Vec3) -> Sag {
    let mut sag = Sag::default();
    let start = now.saturating_sub(MEMORY).max(cast(kit, now));
    let frames = iter::successors(Some(start), |time| Some(*time + FRAME));
    let places = frames
        .take_while(|time| *time <= now)
        .map(|time| away(kit, time, tip).unwrap_or(tip));
    let mut last = None;
    for place in places {
        let moved = place - last.replace(place).unwrap_or(place);
        let is_still = moved.length_squared() <= 0.1;
        sag.height.follow(f32::from(is_still), 0.75);
        let rise = match moved.z > 0.0 {
            true => moved.z.powf(0.1),
            false => moved.z,
        };
        sag.rise.follow(rise, 1.0);
    }
    sag
}

/// Returns when the bobber left the rod for the last time.
fn cast(kit: &Kit, now: Duration) -> Duration {
    let start = |time| Some((time - kit.is_out.at(time)?.0, *kit.is_out.at(time)?.1));
    let last = match start(now) {
        Some((since, false)) => since.checked_sub(FRAME).and_then(start),
        last => last,
    };
    last.map_or(Duration::ZERO, |(since, _)| since)
}

#[cfg(test)]
mod tests {
    use lycan_recording::UnixTime;

    use super::*;

    #[test]
    fn a_line_only_hangs_while_the_bobber_is_out() {
        let tip = Vec3::Z * 100.0;
        let mut kit = Kit::default();
        let at = |millis| UnixTime::from_millis(millis);
        kit.is_out.add(at(1000), true);
        kit.bobber.add(at(1000), tip);
        kit.bobber.add(at(1050), tip + vec3(50.0, 0.0, -10.0));
        kit.bobber.add(at(1500), vec3(300.0, 0.0, 0.0));
        kit.is_out.add(at(9000), false);
        let line = |millis| points(&kit, at(millis).since_epoch(), tip);
        assert_eq!(line(500), None);
        let still = line(8000).unwrap();
        assert_eq!(still.len(), PARTS + 1);
        assert_eq!(still[0], Vec3::ZERO);
        assert!(still[PARTS].abs_diff_eq(vec3(300.0, 0.0, -100.0), 1e-3));
        // The bobber is 100 inches below the tip, so the middle sags by 2 times the curve.
        let middle = still[PARTS / 2].z;
        assert!((middle + 50.0 + 10.44).abs() < 0.1, "{middle}");
        // It has not settled right after the bobber came down.
        assert!(line(1600).unwrap()[PARTS / 2].z > middle + 5.0);
        assert!(line(9500).is_some());
        assert_eq!(line(10_000), None);
    }
}
