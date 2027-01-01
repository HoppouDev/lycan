//! Reads the meshes of models, and writes models with parts of them.

pub(crate) mod bones;
mod buffer;
pub(crate) mod morph;
pub(crate) mod physics;
pub(crate) mod raw;

use heatel::kv3::Value;

use self::buffer::Buffer;
use crate::error::Error;
use crate::kv3::{self, list, number};
use crate::mesh::{Corners, Mesh};
use crate::resource::Resource;

/// Is the bit in the mask of a mesh that is part of the most detailed form.
const MOST_DETAILED: u64 = 1;

/// Is everything in a model that has the same material.
#[derive(Debug)]
pub(crate) struct Part {
    pub(crate) mesh: Mesh,
    pub(crate) material: String,
}

/// Is a mesh in the most detailed form of a model.
struct Shown {
    /// Is what the file says about it.
    data: Value,
    parts: Vec<Part>,
    /// Is the part of the body that it belongs to, with the name of this form, if there are others.
    choice: Option<Choice>,
}

/// Is the name of a part of a body that has several forms, and that of one of them.
pub(crate) type Choice = (String, String);

/// Reads the most detailed form of a model without its bones, because nothing on a map moves.
pub(crate) fn read(file: &Resource) -> Result<Vec<Part>, Error> {
    let data = kv3::read(file.block("DATA")?)?;
    let meshes = meshes(file, &data, |buffer| buffer.vertices())?;
    Ok(meshes.into_iter().flat_map(|mesh| mesh.parts).collect())
}

/// Returns each mesh in the most detailed form.
fn meshes(
    file: &Resource,
    data: &Value,
    corners: impl Fn(&Buffer) -> Result<Corners, Error>,
) -> Result<Vec<Shown>, Error> {
    // Models with a single form have no masks.
    let masks = list(data, "m_refLODGroupMasks");
    let is_shown = |i: usize| {
        let mask = masks.get(i).and_then(Value::as_u64);
        mask.is_none_or(|mask| mask & MOST_DETAILED != 0)
    };
    let meshes = file.blocks("MDAT").zip(file.blocks("MBUF")).enumerate();
    let meshes = meshes.filter(|(i, _)| is_shown(*i));
    let meshes = meshes.map(|(i, (named, buffers))| {
        let shown = kv3::read(named)?;
        let [vertices, indices] = Buffer::read_all(buffers)?;
        let vertices: Vec<Corners> = vertices.iter().map(&corners).collect::<Result<_, _>>()?;
        let indices: Vec<Vec<u32>> = indices
            .iter()
            .map(Buffer::indices)
            .collect::<Result<_, _>>()?;
        let parts = calls(&shown).map(|call| part(call, &vertices, &indices));
        let parts = parts.collect::<Result<_, _>>()?;
        Ok(Shown {
            data: shown,
            parts,
            choice: choice(data, i),
        })
    });
    meshes.collect()
}

/// Returns which form of which part of the body a mesh is, or nothing if it is always shown.
fn choice(data: &Value, mesh: usize) -> Option<Choice> {
    let mask = list(data, "m_refMeshGroupMasks").get(mesh)?.as_i64()?;
    let groups = list(data, "m_meshGroups").iter().enumerate();
    let mut groups = groups.filter(|(i, _)| *i < 64 && mask >> i & 1 == 1);
    let (name, form) = groups.next()?.1.as_str()?.split_once("_@")?;
    // Whatever is part of several forms belongs to the rest of the body.
    groups
        .next()
        .is_none()
        .then(|| (name.to_owned(), form.to_owned()))
}

/// Returns the commands with which the game draws a mesh.
fn calls(data: &Value) -> impl Iterator<Item = &Value> {
    let objects = list(data, "m_sceneObjects").iter();
    objects.flat_map(|object| list(object, "m_drawCalls"))
}

/// Returns what one command of the game draws.
fn part(call: &Value, vertices: &[Corners], indices: &[Vec<u32>]) -> Result<Part, Error> {
    let vertices = buffer(list(call, "m_vertexBuffers").first(), vertices)?;
    let corners = drawn(call, indices)?;
    let count = vertices.positions.len();
    if corners.iter().any(|corner| *corner as usize >= count) {
        return Err(Error::Short);
    }
    let material = call.get("m_material").and_then(Value::as_str);
    Ok(Part {
        mesh: vertices.part(corners),
        material: material.unwrap_or_default().to_owned(),
    })
}

/// Returns the buffer that a command names.
fn buffer<'a, T>(named: Option<&Value>, buffers: &'a [T]) -> Result<&'a T, Error> {
    let number = named.and_then(|named| number(named, "m_hBuffer"));
    let buffer = number.and_then(|number| buffers.get(number));
    buffer.ok_or(Error::Missing("buffer"))
}

/// Returns the number of each corner of the triangles that a command draws, which can be missing.
fn drawn(call: &Value, indices: &[Vec<u32>]) -> Result<Vec<u32>, Error> {
    let indices = buffer(call.get("m_indexBuffer"), indices)?;
    let start = number(call, "m_nStartIndex").unwrap_or(0);
    let count = number(call, "m_nIndexCount").unwrap_or(0) / 3 * 3;
    let base = number(call, "m_nBaseVertex").unwrap_or(0);
    let indices = start
        .checked_add(count)
        .and_then(|end| indices.get(start..end));
    let corners = indices.ok_or(Error::Short)?.iter();
    let corners = corners.map(|index| u32::try_from(base.checked_add(*index as usize)?).ok());
    corners.collect::<Option<_>>().ok_or(Error::Short)
}

#[cfg(test)]
mod tests {
    use glam::{Vec3, Vec4};
    use serde_json::json;

    use super::*;
    use crate::kv3::tests::write;
    use crate::resource::tests::{Packing, file};

    /// Writes a model with one square, whose second form has no buffers.
    fn model(packing: Packing, indices: [u16; 6]) -> Vec<u8> {
        let data = json!({ "m_refLODGroupMasks": [1, 2] });
        let mesh = json!({ "m_sceneObjects": [{ "m_drawCalls": [{
            "m_vertexBuffers": [{ "m_hBuffer": 0 }], "m_indexBuffer": { "m_hBuffer": 0 },
            "m_nStartIndex": 0, "m_nIndexCount": 6, "m_nBaseVertex": 0, "m_material": "a.vmat",
        }] }] });
        file(
            &[
                ("DATA", &write(&data, Packing::Packed)),
                ("MDAT", &write(&mesh, Packing::Packed)),
                ("MBUF", &buffer::tests::square(packing, indices)),
                ("MDAT", b"broken"),
                ("MBUF", b"broken"),
            ],
            b"",
        )
    }

    #[test]
    fn reads_only_the_most_detailed_form() {
        for packing in [Packing::Plain, Packing::Packed] {
            let file = Resource::new(model(packing, [0, 1, 3, 0, 3, 2])).unwrap();
            let parts = read(&file).unwrap();
            assert_eq!(parts.len(), 1);
            let mesh = &parts[0].mesh;
            assert_eq!((parts[0].material.as_str(), mesh.len()), ("a.vmat", 2));
            let corners = mesh.corners();
            assert!(corners.bones.is_empty() && corners.weights.is_empty());
            for corner in mesh.triangles().as_flattened() {
                let corner = *corner as usize;
                assert_eq!(corners.positions[corner].truncate(), corners.uvs[corner]);
                assert!(corners.normals[corner].abs_diff_eq(Vec3::Z, 0.01));
                assert!(corners.tangents[corner].abs_diff_eq(Vec4::new(1.0, 0.0, 0.0, 1.0), 0.01));
            }
        }
    }

    #[test]
    fn a_part_of_a_body_can_have_several_forms() {
        let groups = ["wings_@0", "wings_@1", "autodefault"];
        let data = json!({ "m_meshGroups": groups, "m_refMeshGroupMasks": [4, 2, 1, 3, -1] });
        let file = Resource::new(file(&[("DATA", &write(&data, Packing::Packed))], b"")).unwrap();
        let data = kv3::read(file.block("DATA").unwrap()).unwrap();
        let forms = (0..6).map(|mesh| choice(&data, mesh).map(|(_, form)| form));
        let forms: Vec<Option<String>> = forms.collect();
        let forms: Vec<_> = forms.iter().map(Option::as_deref).collect();
        let expected = [None, Some("1"), Some("0"), None, None, None];
        assert_eq!(forms, expected);
    }

    #[test]
    fn rejects_corners_that_are_missing() {
        let file = Resource::new(model(Packing::Plain, [0, 1, 3, 0, 3, 4])).unwrap();
        assert!(matches!(read(&file), Err(Error::Short)));
    }
}
