//! Reads the meshes of models.

#[cfg_attr(not(test), expect(dead_code, reason = "characters are not read yet"))]
pub(crate) mod bones;
mod buffer;
#[cfg_attr(not(test), expect(dead_code, reason = "characters are not read yet"))]
pub(crate) mod physics;

use heatel::kv3::Value;

use self::buffer::Buffer;
use crate::error::Error;
use crate::kv3;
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

/// Reads the most detailed form of a model without its bones, because nothing on a map moves.
pub(crate) fn read(file: &Resource) -> Result<Vec<Part>, Error> {
    let data = kv3::read(file.block("DATA")?)?;
    let meshes = meshes(file, &data, |buffer| buffer.vertices())?;
    Ok(meshes.into_iter().flat_map(|(_, parts)| parts).collect())
}

/// Returns the parts of each mesh in the most detailed form, with what the file says about it.
fn meshes(
    file: &Resource,
    data: &Value,
    corners: impl Fn(&Buffer) -> Result<Corners, Error>,
) -> Result<Vec<(Value, Vec<Part>)>, Error> {
    // Models with a single form have no masks.
    let masks = list(data, "m_refLODGroupMasks");
    let is_shown = |i: usize| {
        let mask = masks.get(i).and_then(Value::as_u64);
        mask.is_none_or(|mask| mask & MOST_DETAILED != 0)
    };
    let meshes = file.blocks("MDAT").zip(file.blocks("MBUF")).enumerate();
    let meshes = meshes.filter(|(i, _)| is_shown(*i));
    let meshes = meshes.map(|(_, (data, buffers))| {
        let data = kv3::read(data)?;
        let [vertices, indices] = Buffer::read_all(buffers)?;
        let vertices: Vec<Corners> = vertices.iter().map(&corners).collect::<Result<_, _>>()?;
        let indices: Vec<Vec<u32>> = indices
            .iter()
            .map(Buffer::indices)
            .collect::<Result<_, _>>()?;
        let objects = list(&data, "m_sceneObjects").iter();
        let calls = objects.flat_map(|object| list(object, "m_drawCalls"));
        let parts = calls.map(|call| part(call, &vertices, &indices));
        let parts = parts.collect::<Result<_, _>>()?;
        Ok((data, parts))
    });
    meshes.collect()
}

/// Returns the values of a list in an object, or none for anything else.
fn list<'a>(object: &'a Value, name: &str) -> &'a [Value] {
    let list = object.get(name).and_then(Value::as_array);
    list.unwrap_or_default()
}

/// Returns a number in an object that counts something.
fn number(object: &Value, name: &str) -> Option<usize> {
    usize::try_from(object.get(name)?.as_u64()?).ok()
}

/// Returns a number in an object that measures something.
fn float(object: &Value, name: &str) -> Option<f32> {
    real(object.get(name)?)
}

/// Returns the numbers of a list, if there are as many.
fn numbers<const N: usize>(list: &Value) -> Option<[f32; N]> {
    let numbers = list.as_array()?.iter().map(real);
    numbers.collect::<Option<Vec<_>>>()?.try_into().ok()
}

/// Returns a number, unless it is infinite or none.
fn real(number: &Value) -> Option<f32> {
    Some(number.as_f64()? as f32).filter(|number| number.is_finite())
}

/// Returns what one command of the game draws.
fn part(call: &Value, vertices: &[Corners], indices: &[Vec<u32>]) -> Result<Part, Error> {
    let buffer = |object: Option<&Value>| number(object?, "m_hBuffer");
    let vertices = buffer(list(call, "m_vertexBuffers").first()).and_then(|i| vertices.get(i));
    let indices = buffer(call.get("m_indexBuffer")).and_then(|i| indices.get(i));
    let (vertices, indices) = vertices.zip(indices).ok_or(Error::Missing("buffer"))?;
    let start = number(call, "m_nStartIndex").unwrap_or(0);
    let count = number(call, "m_nIndexCount").unwrap_or(0) / 3 * 3;
    let base = number(call, "m_nBaseVertex").unwrap_or(0);
    let indices = start
        .checked_add(count)
        .and_then(|end| indices.get(start..end));
    let mut corners = Vec::with_capacity(count);
    for index in indices.ok_or(Error::Short)? {
        let corner = base + *index as usize;
        if corner >= vertices.positions.len() {
            return Err(Error::Short);
        }
        corners.push(corner as u32);
    }
    let material = call.get("m_material").and_then(Value::as_str);
    let material = material.unwrap_or_default().to_owned();
    Ok(Part {
        mesh: vertices.part(corners),
        material,
    })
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
    fn rejects_corners_that_are_missing() {
        let file = Resource::new(model(Packing::Plain, [0, 1, 3, 0, 3, 4])).unwrap();
        assert!(matches!(read(&file), Err(Error::Short)));
    }
}
