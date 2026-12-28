//! Reads the pictures of its surroundings that the game baked for reflections.

use glam::{Affine3A, Vec3};
use serde_json::Value;

use crate::json::{numbers, path};

/// Is how many probes a map can have, which is as many as Bevy gives to a camera.
const MOST: usize = 8;
/// Is how far each side of a box reaches out in the game, so that its edge is not seen.
const EDGE: f32 = 0.5;

/// Is a box in which surfaces reflect the same picture. The first of several is in front.
///
/// Probes that cover nothing with a picture are left out, because everything else reflects nothing.
#[derive(Clone, Debug, PartialEq)]
pub struct Probe<T = usize> {
    /// Is where the picture was taken from, with the directions and the size of the box.
    pub place: Affine3A,
    /// Is the corner of the box with the lowest numbers, as seen from its place.
    pub low: Vec3,
    /// Is the opposite corner.
    pub high: Vec3,
    /// Is how far the probe fades out beyond its box.
    pub fade: f32,
    /// Has the picture, without which it is black.
    pub picture: Option<T>,
}

impl Probe<String> {
    /// Reads a component of the scene, and returns its probe with its priority.
    pub(crate) fn read(component: &Value, place: Affine3A) -> Option<(i64, Self)> {
        if component["__type"] != "Sandbox.EnvmapProbe" || component["Mode"] != "Baked" {
            return None;
        }
        let corner = |name: &str| numbers(&component["Bounds"][name]).map(Vec3::from_array);
        let (low, high) = corner("Mins").zip(corner("Maxs"))?;
        let probe = Probe {
            place,
            low: low - EDGE,
            high: high + EDGE,
            fade: component["Feathering"]
                .as_f64()
                .unwrap_or_default()
                .max(0.0) as f32,
            picture: path(&component["BakedTexture"]).map(str::to_owned),
        };
        let is_usable = place.is_finite() && place.matrix3.determinant() != 0.0;
        let has_space = low.is_finite() && high.is_finite() && low.cmplt(high).all();
        let probe = Some(probe).filter(|probe| is_usable && has_space && probe.fade.is_finite());
        Some((component["Priority"].as_i64().unwrap_or_default(), probe?))
    }

    /// Returns those that reflect something or cover others that do, in the order of the game.
    pub(crate) fn needed(mut probes: Vec<(i64, Self)>) -> Vec<Self> {
        probes
            .sort_by(|(one, a), (other, b)| other.cmp(one).then(a.volume().total_cmp(&b.volume())));
        let probes: Vec<Probe<String>> = probes.into_iter().map(|(_, probe)| probe).collect();
        let is_needed = |i: usize| {
            let covered = &probes[i + 1..];
            let mut covered = covered.iter().filter(|probe| probe.picture.is_some());
            probes[i].picture.is_some() || covered.any(|other| probes[i].touches(other))
        };
        let needed: Vec<bool> = (0..probes.len()).map(is_needed).collect();
        let probes = probes.into_iter().zip(needed);
        let probes = probes.filter_map(|(probe, is_needed)| is_needed.then_some(probe));
        probes.take(MOST).collect()
    }

    fn volume(&self) -> f32 {
        let size = self.high - self.low;
        size.element_product() * self.place.matrix3.determinant().abs()
    }

    /// Returns whether both boxes might share a place.
    fn touches(&self, other: &Self) -> bool {
        let ([low, high], [others_low, others_high]) = (self.space(), other.space());
        low.cmple(others_high).all() && others_low.cmple(high).all()
    }

    /// Returns the corners of the space on the map that the probe is in.
    fn space(&self) -> [Vec3; 2] {
        let [low, high] = [self.low - self.fade, self.high + self.fade];
        let middle = self.place.transform_point3(low.midpoint(high));
        let half = (high - low) * 0.5;
        let axes = self.place.matrix3;
        let reach =
            axes.x_axis.abs() * half.x + axes.y_axis.abs() * half.y + axes.z_axis.abs() * half.z;
        [middle - Vec3::from(reach), middle + Vec3::from(reach)]
    }
}

impl<T> Probe<T> {
    /// Replaces the picture, without which the probe is black.
    pub(crate) fn with<U>(&self, find: impl FnOnce(&T) -> Option<U>) -> Probe<U> {
        Probe {
            place: self.place,
            low: self.low,
            high: self.high,
            fade: self.fade,
            picture: self.picture.as_ref().and_then(find),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn probe(x: f32, priority: i32, half: f32, picture: Option<&str>) -> (i64, Probe<String>) {
        let component = json!({
            "__type": "Sandbox.EnvmapProbe", "Mode": "Baked", "Priority": priority,
            "Bounds": {
                "Mins": format!("-{half},-{half},-{half}"), "Maxs": format!("{half},{half},{half}"),
            },
            "Feathering": 1, "BakedTexture": picture.map(|path| json!({ "Path": path })),
        });
        Probe::read(&component, Affine3A::from_translation(Vec3::X * x)).unwrap()
    }

    #[test]
    fn only_what_is_in_front_of_a_picture_is_needed() {
        let probes = vec![
            // This one is behind everything.
            probe(0.0, 0, 1000.0, None),
            probe(0.0, 2, 10.0, Some("a.vtex")),
            // This one is smaller, but too far away.
            probe(50.0, 2, 5.0, None),
            probe(12.0, 2, 5.0, None),
            probe(0.0, 9, 20.0, None),
        ];
        let needed = Probe::needed(probes);
        let places: Vec<f32> = needed
            .iter()
            .map(|probe| probe.place.translation.x)
            .collect();
        assert_eq!(places, [0.0, 12.0, 0.0]);
        assert_eq!(needed[2].picture.as_deref(), Some("a.vtex"));
        assert_eq!(needed[2].high, Vec3::splat(10.5));
    }

    #[test]
    fn a_box_without_space_is_no_probe() {
        let component = json!({
            "__type": "Sandbox.EnvmapProbe", "Mode": "Baked",
            "Bounds": { "Mins": "1,1,1", "Maxs": "0,0,0" },
        });
        assert_eq!(Probe::read(&component, Affine3A::IDENTITY), None);
    }
}
