//! Reads the meshes of models.

mod buffer;

use serde_json::Value;

use self::buffer::Buffer;
use crate::error::Error;
use crate::kv3;
use crate::mesh::{Corners, Mesh};
use crate::resource::Resource;

/// Is everything in a model that has the same material.
#[derive(Debug)]
pub(crate) struct Part {
    pub(crate) mesh: Mesh,
    pub(crate) material: String,
}

/// Is the bit in the mask of a mesh that is part of the most detailed form.
const MOST_DETAILED: u64 = 1;

/// Reads the most detailed form of a model.
pub(crate) fn read(file: &Resource) -> Result<Vec<Part>, Error> {
    // Models with a single form have no masks.
    let data = kv3::read(file.block("DATA")?)?;
    let masks = data["m_refLODGroupMasks"].as_array();
    let is_shown = |i: usize| {
        let mask = masks.and_then(|masks| masks.get(i)?.as_u64());
        mask.is_none_or(|mask| mask & MOST_DETAILED != 0)
    };
    let mut parts = Vec::new();
    let meshes = file.blocks("MDAT").zip(file.blocks("MBUF")).enumerate();
    for (_, (data, buffers)) in meshes.filter(|(i, _)| is_shown(*i)) {
        let data = kv3::read(data)?;
        let [vertices, indices] = Buffer::read_all(buffers)?;
        let vertices: Vec<Corners> = vertices
            .iter()
            .map(Buffer::vertices)
            .collect::<Result<_, _>>()?;
        let indices: Vec<Vec<u32>> = indices
            .iter()
            .map(Buffer::indices)
            .collect::<Result<_, _>>()?;
        let objects = data["m_sceneObjects"].as_array().into_iter().flatten();
        for call in
            objects.flat_map(|object| object["m_drawCalls"].as_array().into_iter().flatten())
        {
            parts.push(part(call, &vertices, &indices)?);
        }
    }
    Ok(parts)
}

/// Returns what one command of the game draws.
fn part(call: &Value, vertices: &[Corners], indices: &[Vec<u32>]) -> Result<Part, Error> {
    let number = |value: &Value| {
        value
            .as_u64()
            .and_then(|number| usize::try_from(number).ok())
    };
    let vertices = number(&call["m_vertexBuffers"][0]["m_hBuffer"]).and_then(|i| vertices.get(i));
    let indices = number(&call["m_indexBuffer"]["m_hBuffer"]).and_then(|i| indices.get(i));
    let (vertices, indices) = vertices.zip(indices).ok_or(Error::Missing("buffer"))?;
    let start = number(&call["m_nStartIndex"]).unwrap_or(0);
    let count = number(&call["m_nIndexCount"]).unwrap_or(0) / 3 * 3;
    let base = number(&call["m_nBaseVertex"]).unwrap_or(0);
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
    let material = call["m_material"].as_str().unwrap_or_default().to_owned();
    Ok(Part {
        mesh: vertices.part(corners),
        material,
    })
}

#[cfg(test)]
mod tests {
    use glam::Vec3;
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
            for corner in mesh.triangles().as_flattened() {
                let corner = *corner as usize;
                assert_eq!(corners.positions[corner].truncate(), corners.uvs[corner]);
                assert!(corners.normals[corner].abs_diff_eq(Vec3::Z, 0.01));
            }
        }
    }

    #[test]
    fn rejects_corners_that_are_missing() {
        let file = Resource::new(model(Packing::Plain, [0, 1, 3, 0, 3, 4])).unwrap();
        assert!(matches!(read(&file), Err(Error::Short)));
    }
}
