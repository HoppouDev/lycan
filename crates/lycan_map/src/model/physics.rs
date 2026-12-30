//! Reads the bodies and joints of models, with which they can fall over.

use glam::{Quat, Vec3};
use heatel::kv3::Value;
use serde_json::Value as Json;

use super::bones::{Bone, find};
use crate::error::Error;
use crate::json;
use crate::kv3::{self, float, list, number, numbers};
use crate::resource::Resource;

/// Is what models call the surface `default`, which is the only one that players have.
const DEFAULT: u64 = 1_977_497_166;

/// Says how something slides, bounces and weighs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Surface {
    /// Is how much it slows what slides on it.
    pub friction: f32,
    /// Is the share of its speed that something keeps when it bounces off.
    pub elasticity: f32,
    /// Is in kilograms per cubic meter.
    pub density: f32,
    /// Is how much it slows what rolls on it.
    pub rolling_resistance: f32,
    /// Is the speed in inches per second below which nothing bounces off.
    pub bounce_threshold: f32,
}

impl Default for Surface {
    /// Returns what the game uses for values that a surface doesn't have.
    fn default() -> Self {
        Surface {
            friction: 0.8,
            elasticity: 0.25,
            density: 2000.0,
            rolling_resistance: 0.0,
            bounce_threshold: 40.0,
        }
    }
}

impl Surface {
    /// Reads a surface from its file.
    pub(crate) fn read(file: &Resource) -> Result<Self, Error> {
        let (file, without) = (file.json()?, Surface::default());
        let value = |name: &str, without: f32| {
            let value = file[name].as_f64().map(|value| value as f32);
            value.unwrap_or(without)
        };
        Ok(Surface {
            friction: value("Friction", without.friction),
            elasticity: value("Elasticity", without.elasticity),
            density: value("Density", without.density),
            rolling_resistance: value("RollingResistance", without.rolling_resistance),
            bounce_threshold: value("BounceThreshold", without.bounce_threshold),
        })
    }
}

/// Is the form of something that others can touch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Solid {
    /// Has everything up to a distance from the line between two places.
    Capsule {
        /// Are where the line ends.
        ends: [Vec3; 2],
        /// Is the distance.
        radius: f32,
    },
    /// Has everything in a box.
    Box {
        /// Is the middle of the box.
        center: Vec3,
        /// Are the lengths of its sides.
        size: Vec3,
    },
}

impl Solid {
    /// Reads the form of a collider, or returns nothing for other components.
    pub(crate) fn read(component: &Json) -> Option<Result<Self, Error>> {
        let kind = component["__type"].as_str()?;
        if !kind.starts_with("Sandbox.") || !kind.ends_with("Collider") {
            return None;
        }
        let vector = |name| {
            let vector = json::numbers(&component[name]).map(Vec3::from_array);
            vector.ok_or(Error::Missing(name))
        };
        let read = || match kind {
            "Sandbox.CapsuleCollider" => Ok(Solid::Capsule {
                ends: [vector("Start")?, vector("End")?],
                radius: json::number(component, "Radius")?,
            }),
            // This is a capsule without any length.
            "Sandbox.SphereCollider" => Ok(Solid::Capsule {
                ends: [vector("Center")?; 2],
                radius: json::number(component, "Radius")?,
            }),
            "Sandbox.BoxCollider" => Ok(Solid::Box {
                center: vector("Center")?,
                size: vector("Scale")?,
            }),
            _ => Err(Error::Unknown("collider")),
        };
        Some(read())
    }

    /// Returns the same form somewhere else.
    pub(crate) fn moved(self, by: Vec3) -> Self {
        match self {
            Solid::Capsule { ends, radius } => Solid::Capsule {
                ends: ends.map(|end| end + by),
                radius,
            },
            Solid::Box { center, size } => Solid::Box {
                center: center + by,
                size,
            },
        }
    }
}

/// Is something that others can touch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Collider {
    /// Is its form, in inches.
    pub solid: Solid,
    /// Is what it is made of.
    pub surface: Surface,
}

/// Says how something reacts to forces, and what others can touch of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Body {
    /// Are what others can touch of it.
    pub colliders: Vec<Collider>,
    /// Is its mass in kilograms, or nothing if it follows from its size and surface.
    pub mass: Option<f32>,
    /// Is the center of its mass, or nothing if that follows from its form.
    pub mass_center: Option<Vec3>,
    /// Is how fast it loses its speed.
    pub linear_damping: f32,
    /// Is how fast it stops turning.
    pub angular_damping: f32,
    /// Multiplies how hard it is to turn.
    pub inertia: f32,
    /// Multiplies how much gravity pulls it.
    pub gravity: f32,
}

/// Is a part of a character that falls over, which moves with a bone.
#[derive(Clone, Debug, PartialEq)]
pub struct Limb {
    /// Is the number of the bone.
    pub bone: usize,
    /// Is its body, whose places are seen from the bone.
    pub body: Body,
}

/// Is a joint between two limbs, which can bend in all directions and twist.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Joint {
    /// Are the numbers of both limbs.
    pub limbs: [usize; 2],
    /// Are where the joint is, seen from the bone of each limb.
    pub places: [Vec3; 2],
    /// Are how the joint is turned, seen from the bone of each limb.
    ///
    /// It twists around the z axis of these.
    pub turns: [Quat; 2],
    /// Is how far it bends to any side in radians, unless nothing limits it.
    pub swing: Option<f32>,
    /// Is how far it twists to both sides in radians, unless nothing limits it.
    pub twist: Option<[f32; 2]>,
    /// Is what moves it, or slows it.
    pub drive: Drive,
    /// Says whether its limbs touch each other.
    pub collides: bool,
    /// Is the force that breaks it, unless nothing does.
    pub break_force: Option<f32>,
    /// Is the torque that breaks it, unless nothing does.
    pub break_torque: Option<f32>,
}

/// Says what moves a joint, or slows it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Drive {
    /// Slows it with this friction.
    Friction(f32),
    /// Turns it at the same speed all the time, or holds it still.
    Motor {
        /// Is the speed in radians per second around each axis.
        speed: Vec3,
        /// Is the torque that it has at most, in kilograms times square inches per square second.
        torque: f32,
    },
    /// Pulls it to a rotation like a spring.
    Spring {
        /// Is the rotation where it rests.
        rest: Quat,
        /// Is how often it swings in a second.
        frequency: f32,
        /// Is how fast it calms down, where 1 is without swinging.
        damping: f32,
    },
}

impl Drive {
    /// Is the friction that the game gives to joints without any.
    const FRICTION: f32 = 0.5;
}

/// Says how a character falls over.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ragdoll {
    /// Are the parts that fall.
    pub limbs: Vec<Limb>,
    /// Hold them together.
    pub joints: Vec<Joint>,
}

/// Reads how a model with these bones falls over, and names what is left out.
pub(crate) fn read(
    file: &Resource,
    bones: &[Bone],
    surface: Surface,
    problems: &mut Vec<String>,
) -> Result<Ragdoll, Error> {
    let data = kv3::read(file.block("PHYS")?)?;
    let mut problem = |what| problems.push(format!("ragdoll: {}", Error::Unknown(what)));
    let surfaces = list(&data, "m_surfacePropertyHashes");
    if surfaces.iter().any(|name| name.as_u64() != Some(DEFAULT)) {
        problem("surface");
    }
    let names = list(&data, "m_boneNames").iter();
    let limbs = names.zip(list(&data, "m_parts")).map(|(name, part)| {
        let shapes = part.get("m_rnShape")?;
        let others = ["m_spheres", "m_hulls", "m_meshes"];
        if others
            .iter()
            .any(|shapes_of| !list(shapes, shapes_of).is_empty())
        {
            problem("shape");
        }
        Some(Limb {
            bone: find(bones, name)?,
            body: body(part, surface)?,
        })
    });
    let limbs: Option<Vec<Limb>> = limbs.collect();
    let limbs = limbs.ok_or(Error::Unknown("body"))?;
    let mut joints = Vec::new();
    for one in list(&data, "m_joints") {
        match one.get("m_nType").and_then(Value::as_u64) {
            // The game makes the same joint of these three types.
            Some(1 | 4 | 10) => {
                joints.push(joint(one, limbs.len()).ok_or(Error::Unknown("joint"))?);
            }
            _ => problem("joint"),
        }
    }
    Ok(Ragdoll { limbs, joints })
}

/// Reads the body of a limb.
fn body(part: &Value, surface: Surface) -> Option<Body> {
    let colliders = list(part.get("m_rnShape")?, "m_capsules").iter();
    let colliders = colliders.map(|capsule| {
        let capsule = capsule.get("m_Capsule")?;
        let ends: [Value; 2] = list(capsule, "m_vCenter").to_vec().try_into().ok()?;
        let [a, b] = ends.each_ref().map(numbers::<3>);
        let solid = Solid::Capsule {
            ends: [a?.into(), b?.into()],
            radius: float(capsule, "m_flRadius")?,
        };
        Some(Collider { solid, surface })
    });
    let given = |value: f32| (value != 0.0).then_some(value);
    let has_center = part.get("m_bOverrideMassCenter")?.as_bool()?;
    Some(Body {
        colliders: colliders.collect::<Option<_>>()?,
        mass: given(float(part, "m_flMass")?),
        mass_center: match has_center {
            true => Some(numbers::<3>(part.get("m_vMassCenterOverride")?)?.into()),
            false => None,
        },
        linear_damping: float(part, "m_flLinearDamping")?,
        angular_damping: float(part, "m_flAngularDamping")?,
        inertia: given(float(part, "m_flInertiaScale")?).unwrap_or(1.0),
        gravity: float(part, "m_flGravityScale")?,
    })
}

/// Reads a joint between two of this many limbs.
fn joint(joint: &Value, limbs: usize) -> Option<Joint> {
    let limb = |name| number(joint, name).filter(|limb| *limb < limbs);
    let is = |name| joint.get(name)?.as_bool();
    let limit = |name| {
        let limit = joint.get(name)?;
        Some([float(limit, "m_flMin")?, float(limit, "m_flMax")?])
    };
    let frame = |name| {
        let [x, y, z, _, turn @ ..] = numbers::<8>(joint.get(name)?)?;
        Some((Vec3::new(x, y, z), json::turn(turn)))
    };
    let (first, second) = (frame("m_Frame1")?, frame("m_Frame2")?);
    let drive = if !is("m_bEnableAngularMotor")? {
        Drive::Friction(match is("m_bOverrideFriction")? {
            true => float(joint, "m_flFriction")?,
            false => Drive::FRICTION,
        })
    } else if is("m_bAngularMotorIsSpring")? {
        Drive::Spring {
            rest: json::turn(numbers(joint.get("m_qAngularTargetRotation")?)?),
            frequency: float(joint, "m_flAngularFrequency")?,
            damping: float(joint, "m_flAngularDampingRatio")?,
        }
    } else {
        Drive::Motor {
            speed: numbers::<3>(joint.get("m_vAngularTargetVelocity")?)?.into(),
            torque: float(joint, "m_flMaxTorque")?,
        }
    };
    let strength = |name| Some(Some(float(joint, name)?).filter(|strength| *strength > 0.0));
    let [_, swing] = limit("m_SwingLimit")?;
    Some(Joint {
        limbs: [limb("m_nBody1")?, limb("m_nBody2")?],
        places: [first.0, second.0],
        turns: [first.1, second.1],
        swing: is("m_bEnableSwingLimit")?.then_some(swing),
        twist: is("m_bEnableTwistLimit")?.then_some(limit("m_TwistLimit")?),
        drive,
        collides: is("m_bEnableCollision")?,
        break_force: strength("m_flLinearStrength")?,
        break_torque: strength("m_flAngularStrength")?,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use serde_json::{Value as Json, json};

    use super::*;
    use crate::kv3::tests::write;
    use crate::resource::tests::{Packing, file};

    /// Writes a body with one capsule.
    fn part(mass: f64) -> Json {
        json!({
            "m_flMass": mass, "m_flInertiaScale": mass, "m_flGravityScale": 0.5,
            "m_flLinearDamping": 0.25, "m_flAngularDamping": 2,
            "m_bOverrideMassCenter": mass > 0.0, "m_vMassCenterOverride": [1.0, 2.0, 3.0],
            "m_rnShape": { "m_spheres": [], "m_hulls": [], "m_meshes": [], "m_capsules": [
                { "m_Capsule": { "m_vCenter": [[1.0, 0.0, 0.0], [4.0, 0.0, 0.0]], "m_flRadius": 2.0 } },
            ] },
        })
    }

    /// Writes a ball joint between both bodies.
    fn joint() -> Json {
        json!({
            "m_nType": 4, "m_nBody1": 0, "m_nBody2": 1, "m_bEnableCollision": false,
            "m_Frame1": [4.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0],
            "m_Frame2": [0.0, 0.0, 5.0, 1.0, 0.0, 0.0, 0.0, 1.0],
            "m_bEnableSwingLimit": true, "m_SwingLimit": { "m_flMin": 0.0, "m_flMax": 0.5 },
            "m_bEnableTwistLimit": true, "m_TwistLimit": { "m_flMin": -0.25, "m_flMax": 0.75 },
            "m_bEnableAngularMotor": true, "m_bAngularMotorIsSpring": false,
            "m_vAngularTargetVelocity": [0.0, 0.0, 1.0], "m_flMaxTorque": 300.0,
            "m_qAngularTargetRotation": [1.0, 0.0, 0.0, 0.0],
            "m_flAngularFrequency": 3.0, "m_flAngularDampingRatio": 0.5,
            "m_flLinearStrength": 0.0, "m_flAngularStrength": 9.0,
            "m_bOverrideFriction": false, "m_flFriction": 0.125,
        })
    }

    /// Writes a ragdoll with two bodies on two bones.
    pub(crate) fn compile(change: impl Fn(&mut Json)) -> Vec<u8> {
        let mut data = json!({
            "m_boneNames": ["arm", "root"], "m_parts": [part(0.0), part(3.0)],
            "m_joints": [joint()], "m_surfacePropertyHashes": [DEFAULT],
        });
        change(&mut data);
        write(&data, Packing::Packed)
    }

    /// Returns this ragdoll, and the names of its problems.
    fn ragdoll(change: impl Fn(&mut Json)) -> (Result<Ragdoll, Error>, Vec<String>) {
        let file = Resource::new(file(&[("PHYS", &compile(change))], b"")).unwrap();
        let bones = ["root", "arm"].map(|name| Bone {
            name: name.to_owned(),
            parent: None,
            place: Vec3::ZERO,
            turn: Quat::IDENTITY,
        });
        let mut problems = Vec::new();
        let ragdoll = read(&file, &bones, Surface::default(), &mut problems);
        (ragdoll, problems)
    }

    #[test]
    fn bodies_are_on_their_bones() {
        let (ragdoll, problems) = ragdoll(|_| ());
        let capsule = Collider {
            solid: Solid::Capsule {
                ends: [Vec3::new(1.0, 0.0, 0.0), Vec3::new(4.0, 0.0, 0.0)],
                radius: 2.0,
            },
            surface: Surface::default(),
        };
        // The first body has no mass, center or inertia of its own.
        let arm = Body {
            colliders: vec![capsule],
            mass: None,
            mass_center: None,
            linear_damping: 0.25,
            angular_damping: 2.0,
            inertia: 1.0,
            gravity: 0.5,
        };
        let root = Body {
            mass: Some(3.0),
            mass_center: Some(Vec3::new(1.0, 2.0, 3.0)),
            inertia: 3.0,
            ..arm.clone()
        };
        let limbs = [
            Limb { bone: 1, body: arm },
            Limb {
                bone: 0,
                body: root,
            },
        ];
        assert_eq!(ragdoll.unwrap().limbs, limbs);
        assert!(problems.is_empty(), "{problems:?}");
    }

    #[test]
    fn joints_have_limits_and_something_that_moves_them() {
        let joint = |changes: &[(&str, bool)]| {
            let (ragdoll, _) = ragdoll(|data| {
                for (name, is_on) in changes {
                    data["m_joints"][0][name] = (*is_on).into();
                }
            });
            ragdoll.unwrap().joints[0]
        };
        let expected = Joint {
            limbs: [0, 1],
            places: [Vec3::new(4.0, 0.0, 0.0), Vec3::new(0.0, 0.0, 5.0)],
            turns: [Quat::from_xyzw(0.0, 0.0, 1.0, 0.0), Quat::IDENTITY],
            swing: Some(0.5),
            twist: Some([-0.25, 0.75]),
            drive: Drive::Motor {
                speed: Vec3::Z,
                torque: 300.0,
            },
            collides: false,
            break_force: None,
            break_torque: Some(9.0),
        };
        assert_eq!(joint(&[]), expected);
        let free = joint(&[
            ("m_bEnableSwingLimit", false),
            ("m_bEnableTwistLimit", false),
            ("m_bEnableCollision", true),
        ]);
        assert_eq!((free.swing, free.twist, free.collides), (None, None, true));
        let spring = Drive::Spring {
            rest: Quat::from_xyzw(1.0, 0.0, 0.0, 0.0),
            frequency: 3.0,
            damping: 0.5,
        };
        assert_eq!(joint(&[("m_bAngularMotorIsSpring", true)]).drive, spring);
        let still = ("m_bEnableAngularMotor", false);
        assert_eq!(joint(&[still]).drive, Drive::Friction(0.5));
        let rough = joint(&[still, ("m_bOverrideFriction", true)]);
        assert_eq!(rough.drive, Drive::Friction(0.125));
    }

    #[test]
    fn names_what_it_leaves_out() {
        let (ragdoll, problems) = ragdoll(|data| {
            data["m_joints"] = json!([{ "m_nType": 3 }, joint()]);
            data["m_parts"][0]["m_rnShape"]["m_hulls"] = json!([{}]);
            data["m_surfacePropertyHashes"] = json!([DEFAULT, 1]);
        });
        let ragdoll = ragdoll.unwrap();
        assert_eq!((ragdoll.limbs.len(), ragdoll.joints.len()), (2, 1));
        let expected = ["surface", "shape", "joint"]
            .map(|what| format!("ragdoll: the {what} has an unknown form"));
        assert_eq!(problems, expected);
    }

    #[test]
    fn rejects_joints_and_bodies_of_nothing() {
        let (without_body, _) = ragdoll(|data| data["m_joints"][0]["m_nBody2"] = 2.into());
        assert!(matches!(without_body, Err(Error::Unknown("joint"))));
        let (without_bone, _) = ragdoll(|data| data["m_boneNames"][1] = "tail".into());
        assert!(matches!(without_bone, Err(Error::Unknown("body"))));
    }

    #[test]
    fn a_surface_has_the_values_of_its_file() {
        let data = json!({ "Friction": 0.5, "Density": 700, "BounceThreshold": 35 });
        let file = file(&[("DATA", data.to_string().as_bytes())], b"");
        let surface = Surface::read(&Resource::new(file).unwrap()).unwrap();
        let expected = Surface {
            friction: 0.5,
            density: 700.0,
            bounce_threshold: 35.0,
            ..Surface::default()
        };
        assert_eq!(surface, expected);
    }
}
