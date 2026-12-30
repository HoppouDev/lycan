//! Reads all fish, and how people hold them.

use std::f32::consts::FRAC_PI_2;

use glam::{Affine3A, EulerRot, Quat, Vec2, Vec3};
use rayon::prelude::*;
use serde_json::Value;

use super::gear::Item;
use super::keep;
use crate::error::Error;
use crate::folders::Folders;
use crate::json::{number, numbers, path};
use crate::material::Bend;
use crate::mesh::{Corners, Mesh};
use crate::model::{self, Part};

/// Is the folder with everything that can be caught.
const FISH: &str = "data/fish";
/// Is how many inches a fish needs to be held with both hands, whatever it is.
const LARGE: f32 = 55.0;
/// Is how many radians for each inch a fish bends by its length in inches, which the game has as a curve.
const BENDS: [(f32, f32); 5] = [
    (0.0, 0.02),
    (15.0, 0.0197),
    (21.1, 0.013),
    (57.0, 0.006),
    (200.0, 0.005),
];

/// Says how large a fish is, and how people hold it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Catch {
    /// Are the shortest and the longest length in centimeters.
    pub range: [f32; 2],
    /// Are the lowest and the highest corner of the model at its normal size, in inches.
    pub space: [Vec3; 2],
    /// Says whether people pull it out of the water with both hands.
    pub is_large: bool,
    /// Is how it lies in the hand after it was caught.
    pub caught: Hold,
    /// Is how people show it off with one hand.
    pub small: Hold,
    /// Is how people show it off with both hands.
    pub large: Hold,
}

/// Says where something is that a hand holds, whatever size it has.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hold {
    /// Is where the held place is, seen from the hand.
    pub outside: Affine3A,
    /// Is where the thing is, seen from the held place, before it gets its size.
    pub inside: Affine3A,
}

impl Hold {
    /// Returns where a thing of this size is, seen from the hand.
    #[must_use]
    pub fn at(&self, size: f32) -> Affine3A {
        self.outside * Affine3A::from_scale(Vec3::splat(size)) * self.inside
    }
}

impl Catch {
    /// Returns how many times larger a fish of this many centimeters is than its model.
    #[must_use]
    pub fn size(&self, centimeters: f32) -> f32 {
        let [low, high] = self.range;
        let share = (centimeters - low) / (high - low).max(1e-3);
        0.75 + 0.5 * share.clamp(0.0, 1.0)
    }

    /// Returns how long the model is at its normal size.
    fn length(&self) -> f32 {
        self.space[1].y - self.space[0].y
    }

    /// Returns how people show off a fish of this size, and whether they need both hands.
    #[must_use]
    pub fn shown(&self, size: f32) -> (Hold, bool) {
        match self.is_large || self.length() * size >= LARGE {
            true => (self.large, true),
            false => (self.small, false),
        }
    }

    /// Says how a fish is held that fills this space, by the values in its file.
    fn read(fish: &Value, low: Vec3, high: Vec3) -> Result<Self, Error> {
        let place = |name: &str, turn: &str| {
            let place = numbers(&fish[name]).map_or(Vec3::ZERO, Vec3::from_array);
            let [pitch, yaw, roll] = numbers(&fish[turn]).unwrap_or_default();
            let turn = [yaw, pitch, roll].map(f32::to_radians);
            (place, turn)
        };
        let turned =
            |[yaw, pitch, roll]: [f32; 3]| Quat::from_euler(EulerRot::ZYX, yaw, pitch, roll);
        // It is held at its left side.
        let side = low.midpoint(high).with_x(low.x);
        let (at, turn) = place("CatchHoldOffset", "CatchHoldRotationOffset");
        let caught = Hold {
            outside: Affine3A::from_rotation_translation(turned(turn), at),
            inside: Affine3A::from_translation(-side),
        };
        let (at, mut turn) = place("ShowOffHoldOffset", "ShowOffHoldRotationOffset");
        let model = Affine3A::from_rotation_z(FRAC_PI_2);
        let small = Hold {
            outside: Affine3A::from_rotation_translation(turned(turn), at),
            inside: model,
        };
        turn[2] += FRAC_PI_2;
        let nearer = Affine3A::from_translation(Vec3::Y * 7.0);
        let large = Hold {
            outside: Affine3A::from_rotation_translation(turned(turn), at) * nearer,
            inside: model * Affine3A::from_translation(-side),
        };
        Ok(Catch {
            range: [
                number(fish, "MinCentimeters")?,
                number(fish, "MaxCentimeters")?,
            ],
            space: [low, high],
            is_large: fish["CatchAnimation"] == "LARGE",
            caught,
            small,
            large,
        })
    }
}

/// Reads everything that can be caught.
pub(super) fn read_all(folders: &Folders, problems: &mut Vec<String>) -> Vec<Item> {
    let names = folders.all(FISH, "fish");
    let items = names
        .par_iter()
        .map(|name| (name.as_str(), read(folders, name)));
    keep(problems, items.collect())
}

fn read(folders: &Folders, name: &str) -> Result<Item, Error> {
    let fish = folders.open(name, "fish")?.json()?;
    let name = fish["id"].as_str().ok_or(Error::Missing("name"))?;
    let parts = match path(&fish["Model"]) {
        Some(model) => model::read(&folders.open(model, "model")?)?,
        None => vec![picture(name)],
    };
    let corners = || parts.iter().flat_map(|part| &part.mesh.corners().positions);
    let low = corners().copied().reduce(Vec3::min).unwrap_or_default();
    let high = corners().copied().reduce(Vec3::max).unwrap_or_default();
    let middle = low.midpoint(high);
    let bend = Bend {
        middle: [middle.x, middle.z],
        length: high.y - low.y,
        toward: toward(&fish).to_array(),
        strength: strength(high.y - low.y),
    };
    Ok(Item {
        name: name.to_owned(),
        parts,
        fish: Some((Catch::read(&fish, low, high)?, bend)),
    })
}

/// Returns to which side a fish bends, which has to be across it.
fn toward(fish: &Value) -> Vec3 {
    let own = numbers(&fish["BendDirectionOverride"]).map(Vec3::from_array);
    let own = own.filter(|_| fish["UseBendDirectionOverride"] == true);
    let across = own.unwrap_or(Vec3::X).with_y(0.0);
    across.try_normalize().unwrap_or(Vec3::Z)
}

/// Returns how much a fish of this length bends.
fn strength(length: f32) -> f32 {
    let next = BENDS.iter().position(|(at, _)| *at > length);
    let next = next.unwrap_or(BENDS.len() - 1).max(1);
    let [(start, from), (end, to)] = [BENDS[next - 1], BENDS[next]];
    let share = ((length - start) / (end - start)).clamp(0.0, 1.0);
    from + (to - from) * share
}

/// Returns the flat picture that the game shows for a fish without a model.
fn picture(name: &str) -> Part {
    let mut corners = Corners::default();
    for corner in [Vec2::ZERO, Vec2::X, Vec2::ONE, Vec2::Y] {
        let (across, up) = ((corner.x - 0.5) * 18.7137, (0.5 - corner.y) * 18.7137);
        // Its places are those in the prefab, seen from where a model would be.
        corners
            .positions
            .push(Vec3::new(-0.28, 5.945 - across, up - 0.609));
        corners.normals.push(Vec3::NEG_X);
        corners.uvs.push(corner);
    }
    Part {
        mesh: Mesh::new(corners, vec![0, 1, 2, 0, 2, 3]),
        material: format!("images/fish/icons/{name}.png"),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_long_fish_is_larger_and_needs_both_hands() {
        let fish = json!({
            "MinCentimeters": 10, "MaxCentimeters": 30, "CatchAnimation": "SMALL",
            "ShowOffHoldOffset": "1,2,3",
        });
        let half = Vec3::new(2.0, 25.0, 4.0);
        let fish = Catch::read(&fish, -half, half).unwrap();
        assert_eq!(
            [5.0, 10.0, 20.0, 30.0].map(|cm| fish.size(cm)),
            [0.75, 0.75, 1.0, 1.25]
        );
        assert_eq!(fish.shown(1.0), (fish.small, false));
        assert_eq!(fish.shown(1.25), (fish.large, true));
        // Its left side is in the hand, whatever size it has.
        let side = Vec3::new(-2.0, 0.0, 0.0);
        for size in [0.75, 1.25] {
            let place = fish.caught.at(size).transform_point3(side);
            assert!(place.abs_diff_eq(Vec3::ZERO, 1e-5), "{place}");
        }
        let middle = fish.small.at(1.0).transform_point3(Vec3::ZERO);
        assert!(
            middle.abs_diff_eq(Vec3::new(1.0, 2.0, 3.0), 1e-5),
            "{middle}"
        );
    }

    #[test]
    fn a_fish_bends_to_its_side_and_less_if_it_is_long() {
        let across = |toward: &str| {
            toward_of(&json!({ "UseBendDirectionOverride": true, "BendDirectionOverride": toward }))
        };
        assert_eq!(toward_of(&json!({})), Vec3::X);
        assert_eq!(across("0,0,2"), Vec3::Z);
        // This is the direction in which the fish lies.
        assert_eq!(across("0,1,0"), Vec3::Z);
        assert!((strength(0.0) - 0.02).abs() < 1e-6);
        assert!((strength(39.05) - 0.0095).abs() < 1e-5);
        assert!((strength(900.0) - 0.005).abs() < 1e-6);
    }

    fn toward_of(fish: &Value) -> Vec3 {
        toward(fish)
    }
}
