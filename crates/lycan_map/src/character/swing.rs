//! Reads how bones swing that no pose moves, such as those of ears, hair and skirts.

use glam::{Quat, Vec3};
use serde_json::Value;

use super::prefab::{Object, Prefab};
use crate::error::Error;
use crate::json::{self, number, numbers};
use crate::model::bones::Bone;

/// Is the component that makes a bone swing.
const SWINGING: &str = "Sandbox.Shared.JiggleBones.JiggleBoneCustom";
/// Is how much faster than the real time these components let theirs run.
const HASTE: f32 = 16.0;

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

impl Swing {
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
}
