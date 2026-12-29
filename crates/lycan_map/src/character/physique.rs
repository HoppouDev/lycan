//! Reads how a character moves as a whole, and what others can touch of it.

use glam::{Affine3A, Mat3A, Vec3};
use serde_json::Value;

use super::prefab::{Object, Prefab};
use crate::error::Error;
use crate::json::{list, number, numbers};
use crate::model::physics::{Body, Collider, Solid, Surface};

/// Says how a character moves as long as it does not fall over.
///
/// All values are those with which the game moves its players.
/// The ones that it has but never uses are left out, such as how fast its engine would let them walk.
/// Lengths are in inches, speeds in inches per second, and times in seconds.
#[derive(Clone, Debug, PartialEq)]
pub struct Physique {
    /// Is its body, whose places are seen from between its feet.
    ///
    /// It never sleeps, and gravity leaves it alone while it stands still on the ground.
    pub body: Body,
    /// Say around which axes nothing can turn it.
    pub locked: [bool; 3],
    /// Are the groups that decide what it touches.
    pub tags: Vec<String>,
    /// Is where others find its hand, which is only there while it offers one.
    pub hand: Trigger,
    /// Is how tall it is.
    pub height: f32,
    /// Is how wide it is, of which its capsule has a half as its radius.
    pub width: f32,
    /// Is how fast it loses its speed while it moves or is in the air.
    pub drag: f32,
    /// Is how hard it stops on the ground.
    ///
    /// Until it stands, it loses its speed 10 times this fast.
    /// The friction of its box is then 1 and 100 times this and the friction of the ground.
    pub brake: f32,
    /// Says how it walks.
    pub walk: Walk,
    /// Says how it swims.
    pub swim: Swim,
}

/// Is a place that only notices what is in it.
#[derive(Clone, Debug, PartialEq)]
pub struct Trigger {
    /// Is its form.
    pub solid: Solid,
    /// Are the groups that decide what it notices.
    pub tags: Vec<String>,
}

/// Says how fast a character gets.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pace {
    /// Is its usual speed.
    pub speed: f32,
    /// Is its speed when it hurries.
    pub fast: f32,
    /// Is about how long it takes to get faster.
    pub start_time: f32,
    /// Is about how long it takes to get slower.
    pub stop_time: f32,
}

/// Says how a character walks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Walk {
    /// Says how fast it gets.
    pub pace: Pace,
    /// Is its speed when it takes its time.
    pub slow: f32,
    /// Is its speed while it sits.
    pub sitting: f32,
    /// Is the steepest ground on which it can stand, in radians.
    pub steepest: f32,
    /// Is the highest step that it can go up.
    pub step_up: f32,
    /// Is the highest step that it can go down without falling.
    pub step_down: f32,
}

/// Says how a character swims, with how deep its feet are below the water.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Swim {
    /// Says how fast it gets.
    pub pace: Pace,
    /// Is how deep they are when it floats.
    pub depth: f32,
    /// Is how deep they have to be before it swims.
    pub enter_depth: f32,
    /// Is how deep they still are when it stops swimming.
    pub leave_depth: f32,
}

impl Physique {
    /// Reads how a character moves whose colliders have this surface if they do not say another.
    pub(super) fn read(prefab: &Prefab, surface: Surface) -> Result<Self, Error> {
        let controller = prefab.first("Sandbox.PlayerController")?;
        let body = prefab.first("Sandbox.Rigidbody")?;
        let walk = prefab.first("Sandbox.Movement.MoveModeDefault")?;
        let swim = prefab.first("Sandbox.Movement.MoveModeMouseSwim")?;
        let (mut colliders, mut hand) = (Vec::new(), None);
        for object in prefab.objects() {
            for component in list(&object.value["Components"]) {
                let Some(solid) = solid(component, object.place) else {
                    continue;
                };
                let solid = solid?;
                if component["IsTrigger"] == true {
                    hand.get_or_insert((solid, object));
                } else if object.is_on && component["__enabled"] != false {
                    let surface = change(surface, component);
                    colliders.push(Collider { solid, surface });
                }
            }
        }
        let (hand, place) = hand.ok_or(Error::Missing("trigger"))?;
        // Everything also has the groups of what it is in.
        let own = tags(prefab.objects().first());
        let depth = -number(swim, "TargetWaterOffset")?;
        Ok(Physique {
            body: Body {
                colliders,
                mass: Some(number(controller, "BodyMass")?),
                mass_center: numbers(&body["MassCenterOverride"]).map(Vec3::from_array),
                linear_damping: number(body, "LinearDamping")?,
                angular_damping: number(body, "AngularDamping")?,
                inertia: number(body, "InertiaScale")?,
                gravity: number(body, "GravityScale")?,
            },
            locked: ["Roll", "Pitch", "Yaw"].map(|axis| body["Locking"][axis] == true),
            hand: Trigger {
                solid: hand,
                tags: [own.clone(), tags(Some(place))].concat(),
            },
            tags: own,
            height: number(controller, "BodyHeight")?,
            width: number(controller, "BodyRadius")?,
            drag: number(controller, "AirFriction")?,
            brake: number(controller, "BrakePower")?,
            walk: Walk {
                pace: Pace::read(walk)?,
                slow: number(walk, "SlowWalkSpeed")?,
                sitting: number(walk, "SitWalkSpeed")?,
                steepest: number(walk, "GroundAngle")?.to_radians(),
                step_up: number(walk, "StepUpHeight")?,
                step_down: number(walk, "StepDownHeight")?,
            },
            swim: Swim {
                pace: Pace::read(swim)?,
                depth,
                // The game counts how far the water is below where it would float.
                enter_depth: depth - number(swim, "EntryThreshold")?,
                leave_depth: depth - number(swim, "ExitThreshold")?,
            },
        })
    }
}

impl Pace {
    fn read(component: &Value) -> Result<Self, Error> {
        Ok(Pace {
            speed: number(component, "WalkSpeed")?,
            fast: number(component, "RunSpeed")?,
            // The game calls these speeds, but uses them as times.
            start_time: number(component, "AccelerateSpeed")?,
            stop_time: number(component, "DecelerateSpeed")?,
        })
    }
}

/// Returns the form of a collider, or nothing for other components.
fn solid(component: &Value, place: Affine3A) -> Option<Result<Solid, Error>> {
    let kind = component["__type"].as_str()?;
    if !kind.starts_with("Sandbox.") || !kind.ends_with("Collider") {
        return None;
    }
    let vector = |name| {
        let vector = numbers(&component[name]).map(Vec3::from_array);
        vector.ok_or(Error::Missing(name))
    };
    let read = || {
        // No object of a player that others can touch is turned or has another size.
        if !place.matrix3.abs_diff_eq(Mat3A::IDENTITY, 1e-3) {
            return Err(Error::Unknown("collider"));
        }
        let point = |name| Ok::<_, Error>(place.transform_point3(vector(name)?));
        match kind {
            "Sandbox.CapsuleCollider" => Ok(Solid::Capsule {
                ends: [point("Start")?, point("End")?],
                radius: number(component, "Radius")?,
            }),
            "Sandbox.BoxCollider" => Ok(Solid::Box {
                center: point("Center")?,
                size: vector("Scale")?,
            }),
            _ => Err(Error::Unknown("collider")),
        }
    };
    Some(read())
}

/// Returns a surface with everything that a collider changes about it.
fn change(surface: Surface, collider: &Value) -> Surface {
    let value = |name: &str, without: f32| {
        let value = collider[name].as_f64().map(|value| value as f32);
        value.unwrap_or(without)
    };
    Surface {
        friction: value("Friction", surface.friction),
        elasticity: value("Elasticity", surface.elasticity),
        rolling_resistance: value("RollingResistance", surface.rolling_resistance),
        ..surface
    }
}

/// Returns the groups to which an object belongs.
fn tags(object: Option<&Object>) -> Vec<String> {
    let tags = object.and_then(|object| object.value["Tags"].as_str());
    let tags = tags.unwrap_or_default().split(',').map(str::trim);
    let tags = tags.filter(|tag| !tag.is_empty());
    tags.map(str::to_owned).collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// Writes a player whose hand is off, and changes it.
    fn read(change: impl Fn(&mut Value)) -> Result<Physique, Error> {
        let mut player = json!({
            "Name": "player", "Tags": "solid, player",
            "Components": [
                {
                    "__type": "Sandbox.PlayerController", "BodyMass": 500, "BodyHeight": 60,
                    "BodyRadius": 13, "AirFriction": 0.1, "BrakePower": 1,
                },
                {
                    "__type": "Sandbox.Rigidbody", "MassCenterOverride": "0,0,30",
                    "LinearDamping": 0, "AngularDamping": 1, "InertiaScale": 1, "GravityScale": 1,
                    "Locking": { "Roll": true, "Pitch": false, "Yaw": true, "X": true },
                },
                {
                    "__type": "Sandbox.Movement.MoveModeDefault", "WalkSpeed": 150, "RunSpeed": 300,
                    "AccelerateSpeed": 0.05, "DecelerateSpeed": 0.1, "SlowWalkSpeed": 55,
                    "SitWalkSpeed": 20, "GroundAngle": 180, "StepUpHeight": 18, "StepDownHeight": 17,
                },
                {
                    "__type": "Sandbox.Movement.MoveModeMouseSwim", "WalkSpeed": 100, "RunSpeed": 200,
                    "AccelerateSpeed": 0.1, "DecelerateSpeed": 0.5, "TargetWaterOffset": -40,
                    "EntryThreshold": 10, "ExitThreshold": 20,
                },
            ],
            "Children": [
                { "Position": "0,0,5", "Components": [
                    {
                        "__type": "Sandbox.CapsuleCollider", "Start": "0,0,50", "End": "0,0,30",
                        "Radius": 6.5, "Friction": 0, "Elasticity": null,
                    },
                    { "__type": "Sandbox.BoxCollider", "Center": "0,0,15", "Scale": "13,13,30" },
                    { "__type": "Sandbox.BoxCollider", "__enabled": false, "Center": "0,0,0", "Scale": "1,1,1" },
                ] },
                { "Tags": "trigger", "Enabled": false, "Position": "0,16,20", "Components": [{
                    "__type": "Sandbox.CapsuleCollider", "Start": "0,0,-20", "End": "0,0,20",
                    "Radius": 20, "IsTrigger": true,
                }] },
            ],
        });
        change(&mut player);
        Physique::read(&Prefab::new(&player), Surface::default())
    }

    #[test]
    fn others_touch_what_is_on_and_notice_its_hand() {
        let physique = read(|_| ()).unwrap();
        let capsule = Collider {
            solid: Solid::Capsule {
                ends: [Vec3::new(0.0, 0.0, 55.0), Vec3::new(0.0, 0.0, 35.0)],
                radius: 6.5,
            },
            surface: Surface {
                friction: 0.0,
                ..Surface::default()
            },
        };
        let feet = Collider {
            solid: Solid::Box {
                center: Vec3::new(0.0, 0.0, 20.0),
                size: Vec3::new(13.0, 13.0, 30.0),
            },
            surface: Surface::default(),
        };
        assert_eq!(physique.body.colliders, [capsule, feet]);
        assert_eq!(physique.body.mass_center, Some(Vec3::new(0.0, 0.0, 30.0)));
        assert_eq!(physique.locked, [true, false, true]);
        assert_eq!(physique.tags, ["solid", "player"]);
        let hand = Solid::Capsule {
            ends: [Vec3::new(0.0, 16.0, 0.0), Vec3::new(0.0, 16.0, 40.0)],
            radius: 20.0,
        };
        assert_eq!(physique.hand.solid, hand);
        assert_eq!(physique.hand.tags, ["solid", "player", "trigger"]);
    }

    #[test]
    fn swims_by_how_deep_its_feet_are() {
        let swim = read(|_| ()).unwrap().swim;
        assert_eq!(
            (swim.depth, swim.enter_depth, swim.leave_depth),
            (40.0, 30.0, 20.0)
        );
        assert_eq!((swim.pace.fast, swim.pace.stop_time), (200.0, 0.5));
    }

    #[test]
    fn rejects_colliders_that_it_can_not_describe() {
        let ball = read(|player| {
            player["Children"][0]["Components"][0]["__type"] = "Sandbox.SphereCollider".into();
        });
        assert!(matches!(ball, Err(Error::Unknown("collider"))));
        let turned = read(|player| player["Children"][0]["Rotation"] = "0,0,1,0".into());
        assert!(matches!(turned, Err(Error::Unknown("collider"))));
        let without_hand = read(|player| player["Children"][1] = Value::Null);
        assert!(matches!(without_hand, Err(Error::Missing("trigger"))));
        let without_mass = read(|player| player["Components"][0]["BodyMass"] = Value::Null);
        assert!(matches!(without_mass, Err(Error::Missing("BodyMass"))));
    }
}
