//! Reads how bones swing that no pose moves, such as those of ears, hair and skirts.

use glam::{EulerRot, Quat, Vec3};
use serde_json::Value;

use super::prefab::{Object, Prefab};
use crate::animation::Placed;
use crate::error::Error;
use crate::json::{self, number, numbers};
use crate::model::bones::Bone;

/// Is the component that makes a bone swing.
const SWINGING: &str = "Sandbox.Shared.JiggleBones.JiggleBoneCustom";
/// Is how much faster than the real time these components let theirs run.
const HASTE: f32 = 16.0;
/// Is how many steps of a weight are in each real second, like frames of the game.
pub const STEPS: u32 = 60;
/// Is after how many steps a weight hangs still that starts somewhere.
const SETTLED: u32 = 3 * STEPS;

/// Says how a bone swings while a character moves.
///
/// A weight is pulled back to its place on the bone like by a spring, and the bone turns to where it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Swing {
    /// Is the number of the bone in its piece.
    pub bone: usize,
    /// Is the place around which the bone turns, seen from the bone.
    pub start: Vec3,
    /// Is the place of the weight, seen from the bone.
    pub end: Vec3,
    /// Is how many seconds pass for it in each real one, in which all other values are.
    pub haste: f32,
    /// Is how much force pulls the weight back for each inch.
    pub stiffness: f32,
    /// Is how fast the weight loses its speed.
    pub damping: f32,
    /// Is how many inches the weight can get away from its place.
    pub radius: f32,
    /// Is how heavy the weight is, which only matters for the force that pulls it back.
    pub mass: f32,
    /// Is how much faster the weight falls in each second, in inches per second.
    pub gravity: f32,
    /// Is how much of the movement of the whole character it ignores, from 0 to 1.
    pub calm: f32,
    /// Says how the bone also turns with the legs, if it does.
    pub lean: Option<Lean>,
}

/// Says how a swinging bone turns with the legs, like the front of a skirt.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lean {
    /// Are the numbers of the bones of both legs, of which it follows the one with the smaller pitch.
    pub legs: [usize; 2],
    /// Is how that bone is turned when this one does not lean, seen from the bone that it hangs on.
    pub rest: Quat,
    /// Is how much of the rotation of the leg it takes over, from 0 to 1.
    pub share: f32,
}

/// Is the weight of a bone that swings, in inches with z up on the map.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Weight {
    place: Vec3,
    speed: Vec3,
    /// Is where the bone would be now if it did not swing.
    bone: Placed,
    /// Is where the whole character is.
    root: Vec3,
}

impl Weight {
    /// Creates a weight that hangs still.
    #[must_use]
    pub fn new(swing: &Swing, bone: Placed, root: Vec3) -> Self {
        let mut weight = Weight {
            place: swing.ends(&bone)[1],
            speed: Vec3::ZERO,
            bone,
            root,
        };
        weight.follow(swing, bone, root, SETTLED);
        weight
    }

    /// Goes on for so many steps, in which the bone and the character get to a new place.
    ///
    /// The bone is where it would be if it did not swing.
    pub fn follow(&mut self, swing: &Swing, bone: Placed, root: Vec3, steps: u32) {
        let seconds = swing.haste / STEPS as f32;
        let (from, way) = (self.bone, (root - self.root) * swing.calm);
        for step in 1..=steps {
            let share = step as f32 / steps as f32;
            let [_, still] = swing.ends(&from.toward(&bone, share));
            self.place += way / steps as f32;
            let away = self.place - still;
            self.speed -= away * swing.stiffness / swing.mass * seconds;
            self.speed *= (-swing.damping * seconds).exp();
            self.speed += Vec3::NEG_Z * swing.gravity * seconds;
            self.place += self.speed * seconds;
            self.place = still + (self.place - still).clamp_length_max(swing.radius);
        }
        if steps > 0 {
            (self.bone, self.root) = (bone, root);
        }
    }
}

impl Lean {
    /// Returns how a bone turns on the map with the legs, which are seen from the bone that they hang on.
    #[must_use]
    pub fn turn(&self, legs: [Quat; 2], parent: Quat) -> Quat {
        let pitch = |leg: Quat| leg.to_euler(EulerRot::ZYX).1;
        let [first, other] = legs;
        let leg = if pitch(other) < pitch(first) {
            other
        } else {
            first
        };
        let turn = Quat::IDENTITY.slerp((leg * self.rest.conjugate()).normalize(), self.share);
        parent * turn * parent.conjugate()
    }
}

impl Swing {
    /// Returns where a bone is on the map that would be at `bone`, and also turns by `lean`.
    #[must_use]
    pub fn swung(&self, weight: &Weight, bone: Placed, lean: Quat) -> Placed {
        let [middle, still] = self.ends(&bone);
        let from = (still - middle).try_normalize();
        let to = (weight.place - middle).try_normalize();
        let turn = from.zip(to);
        let turn = turn.map_or(Quat::IDENTITY, |(from, to)| {
            Quat::from_rotation_arc(from, to)
        });
        let turn = turn * lean;
        Placed {
            place: middle + turn * (bone.place - middle),
            turn: (turn * bone.turn).normalize(),
        }
    }

    /// Returns the place around which a bone turns, and that of its weight if it hung still without falling.
    fn ends(&self, bone: &Placed) -> [Vec3; 2] {
        [self.start, self.end].map(|end| bone.place + bone.turn * end)
    }

    /// Reads how the bones of a model swing, which have the names of the objects in its prefab.
    ///
    /// Some dresses still have objects for bones of another one, which move nothing.
    pub(super) fn read_all(prefab: &Prefab, bones: &[Bone]) -> Result<Vec<Self>, Error> {
        let find = |object: &Object| {
            let mut bones = bones.iter();
            bones.position(|bone| object.value["Name"] == bone.name)
        };
        let read = |bone, swing: &Value| {
            let place = |name| {
                let place = numbers(&swing[name]).map(Vec3::from_array);
                place.ok_or(Error::Missing(name))
            };
            let leg = |name| prefab.object(&swing[name]).and_then(find);
            let lean = leg("BoneRotationOffsetSource").map(|source| {
                let other = leg("BoneRotationOffsetSourceAlt").unwrap_or(source);
                let rest = numbers(&swing["_defaultOffsetSourceRotation"]);
                Ok::<_, Error>(Lean {
                    legs: [source, other],
                    rest: json::turn(rest.ok_or(Error::Missing("rotation"))?),
                    share: number(swing, "BoneRotationOffsetWeight")?,
                })
            });
            Ok(Swing {
                bone,
                start: place("StartPoint")?,
                end: place("EndPoint")?,
                haste: number(swing, "Speed")? * HASTE,
                stiffness: number(swing, "Stiffness")?,
                damping: number(swing, "Damping")?,
                radius: number(swing, "Radius")?,
                mass: number(swing, "Mass")?,
                gravity: number(swing, "GravityMultiplier")?,
                calm: number(swing, "RootDeltaMultiplier")?,
                lean: lean.transpose()?,
            })
        };
        let swings = prefab.all(SWINGING);
        let swings = swings.filter_map(|(object, swing)| Some(read(find(object)?, swing)));
        swings.collect()
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::FRAC_PI_2;

    use glam::vec3;
    use serde_json::json;

    use super::*;

    /// Writes a component that makes a bone swing.
    fn swinging(leg: &Value) -> Value {
        json!({
            "__type": SWINGING, "StartPoint": "0,0,0", "EndPoint": "7,0,0", "Speed": 1.5,
            "Stiffness": 2, "Damping": 1, "Radius": 9, "Mass": 3, "GravityMultiplier": 0.5,
            "RootDeltaMultiplier": 0.9, "BoneRotationOffsetSource": leg,
            "BoneRotationOffsetWeight": 0.6, "_defaultOffsetSourceRotation": "0,1,0,0",
        })
    }

    fn read(leg: &Value) -> Result<Vec<Swing>, Error> {
        let root = json!({ "Name": "dress", "Children": [
            { "Name": "skirt", "Components": [swinging(leg)] },
            { "Name": "bow", "Components": [swinging(leg)] },
            { "Name": "leg", "__guid": "left" },
        ] });
        let bones = ["root", "skirt", "leg"].map(|name| Bone {
            name: name.to_owned(),
            parent: None,
            place: Vec3::ZERO,
            turn: Quat::IDENTITY,
        });
        Swing::read_all(&Prefab::new(&root), &bones)
    }

    #[test]
    fn only_bones_swing() {
        let skirt = Swing {
            bone: 1,
            start: Vec3::ZERO,
            end: Vec3::new(7.0, 0.0, 0.0),
            haste: 24.0,
            stiffness: 2.0,
            damping: 1.0,
            radius: 9.0,
            mass: 3.0,
            gravity: 0.5,
            calm: 0.9,
            lean: None,
        };
        assert_eq!(read(&Value::Null).unwrap(), [skirt]);
        let lean = Lean {
            legs: [2, 2],
            rest: Quat::from_xyzw(0.0, 1.0, 0.0, 0.0),
            share: 0.6,
        };
        let skirt = Swing {
            lean: Some(lean),
            ..skirt
        };
        assert_eq!(read(&json!({ "go": "left" })).unwrap(), [skirt]);
    }

    const EAR: Swing = Swing {
        bone: 0,
        start: Vec3::ZERO,
        end: Vec3::new(0.0, 0.0, 10.0),
        haste: 16.0,
        stiffness: 0.5,
        damping: 0.5,
        radius: 4.0,
        mass: 1.0,
        gravity: 1.0,
        calm: 0.0,
        lean: None,
    };

    fn at(place: Vec3) -> Placed {
        Placed {
            place,
            turn: Quat::IDENTITY,
        }
    }

    #[test]
    fn a_weight_comes_to_rest_where_its_spring_holds_it() {
        let weight = Weight::new(&EAR, at(Vec3::X), Vec3::ZERO);
        // There, the damped pull of the spring in each step is as much as the weight falls.
        let away = weight.place - vec3(1.0, 0.0, 10.0 - 2.0 * (8.0_f32 / 60.0).exp());
        assert!(away.length() < 1e-3, "{weight:?}");
        assert!(weight.speed.length() < 0.2, "{weight:?}");
        let swung = EAR.swung(&weight, at(Vec3::X), Quat::IDENTITY);
        assert!(swung.turn.angle_between(Quat::IDENTITY) < 1e-3);
    }

    #[test]
    fn a_weight_stays_behind_but_never_leaves_its_radius() {
        let mut weight = Weight::new(&EAR, at(Vec3::ZERO), Vec3::ZERO);
        for step in 1..200 {
            let place = Vec3::X * step as f32 * 3.0;
            weight.follow(&EAR, at(place), place, 1);
            let away = weight.place - (place + EAR.end);
            assert!(away.length() < EAR.radius + 1e-3, "{away} at {step}");
            assert!(away.x < 0.0, "{away} at {step}");
        }
        let swung = EAR.swung(&weight, at(Vec3::ZERO), Quat::IDENTITY);
        assert_eq!(swung.place, Vec3::ZERO);
    }

    #[test]
    fn a_calm_bone_ignores_that_the_character_moves() {
        let calm = Swing { calm: 1.0, ..EAR };
        let mut weight = Weight::new(&calm, at(Vec3::ZERO), Vec3::ZERO);
        let before = weight.place;
        let place = Vec3::X * 100.0;
        weight.follow(&calm, at(place), place, 5);
        assert!((weight.place - place).distance(before) < 0.1, "{weight:?}");
    }

    #[test]
    fn a_skirt_follows_the_leg_that_is_further_up() {
        let rest = Quat::from_rotation_y(FRAC_PI_2);
        let lean = Lean {
            legs: [0, 1],
            rest,
            share: 0.5,
        };
        let raised = Quat::from_rotation_y(FRAC_PI_2 - 1.0);
        for legs in [[rest, raised], [raised, rest]] {
            let turn = lean.turn(legs, Quat::IDENTITY);
            assert!(turn.angle_between(Quat::from_rotation_y(-0.5)) < 1e-3);
        }
        let parent = Quat::from_rotation_z(FRAC_PI_2);
        let turn = lean.turn([raised, rest], parent);
        assert!(turn.angle_between(Quat::from_rotation_x(0.5)) < 1e-3);
        assert!(lean.turn([rest; 2], parent).angle_between(Quat::IDENTITY) < 1e-2);
    }
}
