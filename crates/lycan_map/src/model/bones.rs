//! Reads the bones of models, which move the corners of their meshes.

use glam::{Affine3A, Mat4, Quat, Vec3};
use heatel::kv3::Value;

use super::morph::Morphs;
use super::{Choice, Part, Shown, meshes};
use crate::error::Error;
use crate::folders::Folders;
use crate::json;
use crate::kv3::{self, list, numbers};
use crate::mesh::Mesh;
use crate::resource::Resource;

/// Is a bone, or a named place on one, such as where a hand holds things.
#[derive(Clone, Debug, PartialEq)]
pub struct Bone {
    /// Is its name, by which clothes find the bones of a body.
    pub name: String,
    /// Is the number of the bone that it hangs on.
    pub parent: Option<usize>,
    /// Is where it is, seen from that bone.
    pub place: Vec3,
    /// Is how it is turned, seen from that bone.
    pub turn: Quat,
}

/// Says how a mesh follows a bone.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bind {
    /// Is the number of the bone.
    pub bone: usize,
    /// Turns places on the mesh into what the bone sees.
    pub from_mesh: Affine3A,
}

/// Is how far each bone turns on its own to bend a mesh, in radians.
const BEND: f32 = 0.4;

/// Returns where the corners of a mesh are while all of its bones are bent.
///
/// A tail that is straight needs no corners in between until it bends, so only this shows which ones have to stay.
pub(crate) fn bent(mesh: &Mesh, bones: &[Bone], binds: &[Bind]) -> Vec<Vec3> {
    let bend = Quat::from_axis_angle(Vec3::ONE.normalize(), BEND);
    let mut places: Vec<Affine3A> = Vec::with_capacity(bones.len());
    for bone in bones {
        let own = Affine3A::from_rotation_translation(bone.turn * bend, bone.place);
        places.push(bone.parent.map_or(own, |parent| places[parent] * own));
    }
    let moves: Vec<Affine3A> = binds
        .iter()
        .map(|bind| places[bind.bone] * bind.from_mesh)
        .collect();
    let corners = mesh.corners();
    if corners.bones.is_empty() {
        return corners.positions.clone();
    }
    let moved = corners
        .positions
        .iter()
        .zip(&corners.bones)
        .zip(&corners.weights);
    let moved = moved.map(|((place, bones), weights)| {
        let parts = bones
            .iter()
            .zip(weights)
            .filter(|(_, weight)| **weight > 0.0);
        let parts = parts
            .map(|(bone, weight)| moves[usize::from(*bone)].transform_point3(*place) * *weight);
        parts.sum()
    });
    moved.collect()
}

/// Is a model that bones can move.
#[derive(Debug)]
pub(crate) struct Rigged {
    /// Has all bones, each after the one that it hangs on.
    pub(crate) bones: Vec<Bone>,
    /// Has the named places on them.
    pub(crate) attachments: Vec<Bone>,
    /// Has the parts of each mesh, and its bones in the order in which its corners count them.
    pub(crate) meshes: Vec<(Vec<Bind>, Vec<Part>)>,
    /// Are the names of its morphs, in the order of those in its corners.
    pub(crate) morphs: Vec<String>,
    /// Says for each mesh which form of which part of the body it is, if there are others.
    choices: Vec<Option<Choice>>,
}

impl Rigged {
    /// Takes all meshes out that are only one of several forms, and returns a model for each of these.
    pub(crate) fn take_choices(&mut self) -> Vec<(Choice, Rigged)> {
        let mut taken: Vec<(Choice, Rigged)> = Vec::new();
        let meshes = std::mem::take(&mut self.meshes).into_iter();
        for (mesh, choice) in meshes.zip(std::mem::take(&mut self.choices)) {
            let Some(choice) = choice else {
                self.meshes.push(mesh);
                continue;
            };
            match taken.iter_mut().find(|(known, _)| *known == choice) {
                Some((_, model)) => model.meshes.push(mesh),
                None => {
                    let model = Rigged {
                        bones: self.bones.clone(),
                        attachments: Vec::new(),
                        meshes: vec![mesh],
                        morphs: Vec::new(),
                        choices: Vec::new(),
                    };
                    taken.push((choice, model));
                }
            }
        }
        taken
    }
}

/// Reads only the bones of a model.
pub(crate) fn skeleton(file: &Resource) -> Result<Vec<Bone>, Error> {
    let data = kv3::read(file.block("DATA")?)?;
    all(&data).ok_or(Error::Unknown("skeleton"))
}

/// Reads the most detailed form of a model with its bones and morphs.
pub(crate) fn read(folders: &Folders, file: &Resource) -> Result<Rigged, Error> {
    let data = kv3::read(file.block("DATA")?)?;
    let bones = all(&data).ok_or(Error::Unknown("skeleton"))?;
    let morphs = Morphs::read(folders, file)?;
    let corners = |buffer: &super::Buffer| {
        let mut corners = buffer.vertices()?;
        if buffer.has_bones() {
            buffer.add_bones(&mut corners)?;
        }
        morphs.add_to(&mut corners)?;
        Ok(corners)
    };
    let (mut attachments, mut choices) = (Vec::new(), Vec::new());
    let mut all = Vec::new();
    for Shown {
        data: mesh,
        parts,
        choice,
    } in meshes(file, &data, corners)?
    {
        let binds = binds(&mesh, &bones).ok_or(Error::Unknown("skeleton"))?;
        let has_bones = |part: &Part| !part.mesh.corners().bones.is_empty();
        if !binds.is_empty() && !parts.iter().all(has_bones) {
            return Err(Error::Missing("bones"));
        }
        let mut used = parts.iter().flat_map(|part| &part.mesh.corners().bones);
        if used.any(|bones| bones.iter().any(|bone| usize::from(*bone) >= binds.len())) {
            return Err(Error::Missing("bone"));
        }
        attachments.extend(places(&mesh, &bones).ok_or(Error::Unknown("attachment"))?);
        all.push((binds, parts));
        choices.push(choice);
    }
    Ok(Rigged {
        bones,
        attachments,
        meshes: all,
        morphs: morphs.names,
        choices,
    })
}

/// Returns all bones of a model.
fn all(data: &Value) -> Option<Vec<Bone>> {
    let skeleton = data.get("m_modelSkeleton")?;
    let names = [
        "m_boneName",
        "m_nParent",
        "m_bonePosParent",
        "m_boneRotParent",
    ];
    let [names, parents, places, turns] = names.map(|name| list(skeleton, name));
    let bones = names.iter().zip(parents).zip(places.iter().zip(turns));
    let bones = bones
        .enumerate()
        .map(|(i, ((name, parent), (place, turn)))| {
            let parent = match parent.as_i64()? {
                -1 => None,
                // No bone can hang on itself in this order.
                parent => Some(usize::try_from(parent).ok().filter(|parent| *parent < i)?),
            };
            Some(Bone {
                name: name.as_str()?.to_owned(),
                parent,
                place: numbers(place)?.into(),
                turn: json::turn(numbers(turn)?),
            })
        });
    bones.collect()
}

/// Returns how a mesh follows its bones, of which a stiff one has none.
fn binds(mesh: &Value, bones: &[Bone]) -> Option<Vec<Bind>> {
    let skeleton = mesh.get("m_skeleton");
    let skeleton = skeleton.map_or(&[][..], |skeleton| list(skeleton, "m_bones"));
    let binds = skeleton.iter().map(|bone| {
        let [x, y, z]: [[f32; 4]; 3] = bytemuck::cast(numbers::<12>(bone.get("m_invBindPose")?)?);
        let rows = Mat4::from_cols_array_2d(&[x, y, z, [0.0, 0.0, 0.0, 1.0]]);
        Some(Bind {
            bone: find(bones, bone.get("m_boneName")?)?,
            from_mesh: Affine3A::from_mat4(rows.transpose()),
        })
    });
    binds.collect()
}

/// Returns the named places on the bones of a mesh.
fn places(mesh: &Value, bones: &[Bone]) -> Option<Vec<Bone>> {
    let places = list(mesh, "m_attachments").iter().map(|place| {
        let place = place.get("value")?;
        // No place in the game follows several bones.
        let first = |name| list(place, name).first();
        Some(Bone {
            name: place.get("m_name")?.as_str()?.to_owned(),
            parent: Some(find(bones, first("m_influenceNames")?)?),
            place: numbers(first("m_vInfluenceOffsets")?)?.into(),
            turn: json::turn(numbers(first("m_vInfluenceRotations")?)?),
        })
    });
    places.collect()
}

/// Returns the number of the bone with a name.
pub(crate) fn find(bones: &[Bone], name: &Value) -> Option<usize> {
    let name = name.as_str()?;
    bones.iter().position(|bone| bone.name == name)
}

#[cfg(test)]
pub(crate) mod tests {
    use std::f32::consts::FRAC_PI_2;

    use serde_json::{Value as Json, json};

    use std::collections::BTreeSet;
    use std::f32::consts::TAU;

    use glam::Vec2;

    use super::*;
    use crate::kv3::tests::write;
    use crate::mesh::Corners;
    use crate::model::buffer::tests::square;
    use crate::resource::tests::{Packing, file};

    /// Has no files, because these models have no morphs.
    fn nowhere() -> Folders {
        Folders::only("nowhere".into())
    }

    fn model(parents: [i32; 2], names: [&str; 2], packing: Packing) -> Resource {
        Resource::new(compile(parents, names, packing, &["a.vmat"], &[])).unwrap()
    }

    /// Writes a square with an arm to its right, which a mesh and a model count in another order.
    ///
    /// It has the square once for each material.
    pub(crate) fn compile(
        parents: [i32; 2],
        names: [&str; 2],
        packing: Packing,
        materials: &[&str],
        others: &[(&str, &[u8])],
    ) -> Vec<u8> {
        let turn = Quat::from_rotation_z(FRAC_PI_2).to_array();
        let data = json!({ "m_modelSkeleton": {
            "m_boneName": ["root", names[0]], "m_nParent": parents,
            "m_bonePosParent": [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
            "m_boneRotParent": [[0.0, 0.0, 0.0, 1.0], turn],
        } });
        let bone = |name: &str, rows: [f32; 12]| -> Json {
            json!({ "m_boneName": name, "m_invBindPose": rows })
        };
        let calls = materials.iter().map(|material| -> Json {
            json!({
                "m_vertexBuffers": [{ "m_hBuffer": 0 }], "m_indexBuffer": { "m_hBuffer": 0 },
                "m_nIndexCount": 6, "m_material": material,
            })
        });
        let mesh = json!({
            "m_sceneObjects": [{ "m_drawCalls": calls.collect::<Vec<_>>() }],
            "m_skeleton": { "m_bones": [
                bone(names[0], [0.0, 1.0, 0.0, 0.0, -1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0]),
                bone(names[1], [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0]),
            ] },
            "m_attachments": [{ "key": "hold", "value": {
                "m_name": "hold", "m_influenceNames": [names[0], "", ""],
                "m_vInfluenceOffsets": [[0.0, 0.0, 2.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]],
                "m_vInfluenceRotations": [[0.0, 0.0, 0.0, 1.0]],
            } }],
        });
        let blocks = [
            ("DATA", write(&data, packing)),
            ("MDAT", write(&mesh, packing)),
            ("MBUF", square(packing, [0, 1, 3, 0, 3, 2])),
        ];
        let blocks = blocks.each_ref().map(|(name, block)| (*name, &**block));
        file(&[&blocks, others].concat(), b"")
    }

    /// Returns where the bones hold the corners of the only mesh.
    fn held(model: &Rigged) -> Vec<Vec3> {
        let mut places: Vec<Affine3A> = Vec::new();
        for bone in &model.bones {
            let place = Affine3A::from_rotation_translation(bone.turn, bone.place);
            let parent = bone
                .parent
                .map_or(Affine3A::IDENTITY, |parent| places[parent]);
            places.push(parent * place);
        }
        let (binds, parts) = &model.meshes[0];
        let corners = parts[0].mesh.corners();
        let holds = corners.bones.iter().zip(&corners.weights);
        let corners = corners
            .positions
            .iter()
            .zip(holds)
            .map(|(corner, (bones, weights))| {
                let moved = bones.iter().zip(weights).map(|(bone, weight)| {
                    let bind = binds[usize::from(*bone)];
                    (places[bind.bone] * bind.from_mesh).transform_point3(*corner) * *weight
                });
                moved.sum()
            });
        corners.collect()
    }

    #[test]
    fn bones_move_the_corners_that_they_hold() {
        for packing in [Packing::Plain, Packing::Packed] {
            let mut model = read(&nowhere(), &model([-1, 0], ["arm", "root"], packing)).unwrap();
            let corners = &model.meshes[0].1[0].mesh.corners().positions;
            for (held, corner) in held(&model).iter().zip(corners) {
                assert!(held.abs_diff_eq(*corner, 1e-5), "{held} is not {corner}");
            }
            model.bones[1].turn *= Quat::from_rotation_z(FRAC_PI_2);
            // The last corner follows the arm by a fifth, and the root by the rest.
            let expected = [[0.0, 0.0], [1.0, 0.0], [0.0, 0.0], [0.0, 0.6]];
            for (held, expected) in held(&model).iter().zip(expected) {
                let expected = Vec3::new(expected[0], expected[1], 0.0);
                assert!(held.abs_diff_eq(expected, 1e-5), "{held} is not {expected}");
            }
        }
    }

    #[test]
    fn a_named_place_hangs_on_its_bone() {
        let model = read(
            &nowhere(),
            &model([-1, 0], ["arm", "root"], Packing::Packed),
        )
        .unwrap();
        let hold = Bone {
            name: "hold".to_owned(),
            parent: Some(1),
            place: Vec3::new(0.0, 0.0, 2.0),
            turn: Quat::IDENTITY,
        };
        assert_eq!(model.attachments, [hold]);
    }

    #[test]
    fn rejects_bones_that_hang_on_nothing_or_on_each_other() {
        for parents in [[1, 0], [0, 0], [-1, 1], [-1, 2], [-1, -2]] {
            let model = read(
                &nowhere(),
                &model(parents, ["arm", "root"], Packing::Packed),
            );
            assert!(
                matches!(model, Err(Error::Unknown("skeleton"))),
                "{parents:?}"
            );
        }
    }

    #[test]
    fn rejects_meshes_with_bones_that_are_missing() {
        let model = read(&nowhere(), &model([-1, 0], ["arm", "leg"], Packing::Packed));
        assert!(matches!(model, Err(Error::Unknown("skeleton"))));
    }

    #[test]
    fn a_straight_tail_keeps_the_corners_that_it_needs_to_bend() {
        // Each ring of the tail follows a bone of its own.
        const RINGS: usize = 12;
        const SIDES: usize = 16;
        let mut corners = Corners::default();
        for ring in 0..RINGS {
            for side in 0..SIDES {
                let around = Vec2::from_angle(side as f32 / SIDES as f32 * TAU);
                corners.positions.push(around.extend(ring as f32 * 4.0));
                corners.normals.push(around.extend(0.0));
                corners.uvs.push(Vec2::ZERO);
                corners.bones.push([ring as u16, 0, 0, 0]);
                corners.weights.push([1.0, 0.0, 0.0, 0.0]);
            }
        }
        let number = |ring: usize, side: usize| (ring * SIDES + side % SIDES) as u32;
        let sides = (0..RINGS - 1).flat_map(|ring| (0..SIDES).map(move |side| [ring, side]));
        let indices = sides.flat_map(|[ring, side]| {
            let [a, b] = [number(ring, side), number(ring, side + 1)];
            let [c, d] = [number(ring + 1, side), number(ring + 1, side + 1)];
            [a, b, d, a, d, c]
        });
        let tail = Mesh::new(corners, indices.collect());
        let bones = (0..RINGS).map(|ring| Bone {
            name: ring.to_string(),
            parent: ring.checked_sub(1),
            place: if ring == 0 { Vec3::ZERO } else { Vec3::Z * 4.0 },
            turn: Quat::IDENTITY,
        });
        let bones: Vec<Bone> = bones.collect();
        let binds: Vec<Bind> = (0..RINGS)
            .map(|bone| Bind {
                bone,
                from_mesh: Affine3A::from_translation(Vec3::NEG_Z * 4.0 * bone as f32),
            })
            .collect();
        let rings = |places: &[Vec3]| {
            let simpler = tail.simpler(places, 0.1, 0.02).unwrap();
            let bones = simpler.corners().bones.iter();
            bones.map(|bones| bones[0]).collect::<BTreeSet<_>>().len()
        };
        assert!(rings(&tail.corners().positions) < RINGS / 2);
        assert!(rings(&bent(&tail, &bones, &binds)) > RINGS * 2 / 3);
    }
}
