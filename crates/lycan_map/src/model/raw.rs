//! Writes models with some triangles of another one, and with everything that its file says about their corners.

use bytemuck::cast_slice;
use glam::Vec3;

use super::buffer::Buffer;
use super::{Part, buffer, calls, drawn, part};
use crate::cut::Area;
use crate::error::Error;
use crate::kv3::Data::{self, Blob, Float, Int, List, Object, Text};
use crate::kv3::{self, list};
use crate::mesh::Mesh;
use crate::resource::{self, Resource};

/// Is a part of a model with the bytes of its corners.
#[derive(Debug)]
pub(crate) struct Raw {
    pub(crate) part: Part,
    /// Has the corners of the mesh in the same order.
    corners: Buffer<'static>,
}

/// Reads the parts of a model that has a single form, because all others would get lost.
pub(crate) fn read(file: &Resource) -> Result<Vec<Raw>, Error> {
    let mut meshes = file.blocks("MDAT").zip(file.blocks("MBUF"));
    let (Some((data, buffers)), None) = (meshes.next(), meshes.next()) else {
        return Err(Error::Unknown("model"));
    };
    let data = kv3::read(data)?;
    let [vertices, indices] = Buffer::read_all(buffers)?;
    let vertices = vertices.into_iter().map(Buffer::into_unpacked);
    let vertices = vertices.collect::<Result<Vec<_>, _>>()?;
    let corners = vertices.iter().map(Buffer::vertices);
    let corners = corners.collect::<Result<Vec<_>, _>>()?;
    let indices = indices.iter().map(Buffer::indices);
    let indices = indices.collect::<Result<Vec<_>, _>>()?;
    let raw = |call| {
        let [vertex_buffer] = list(call, "m_vertexBuffers") else {
            return Err(Error::Unknown("vertex buffer"));
        };
        let part = part(call, &corners, &indices)?;
        let drawn = drawn(call, &indices)?;
        let vertices = buffer(Some(vertex_buffer), &vertices)?;
        let corners = vertices.part(&sources(&part.mesh, &drawn))?;
        Ok(Raw { part, corners })
    };
    calls(&data).map(raw).collect()
}

/// Returns where each corner of a mesh comes from, given that of each corner of its triangles.
fn sources(mesh: &Mesh, triangles: &[u32]) -> Vec<u32> {
    let mut sources = vec![0; mesh.corners().positions.len()];
    let corners = mesh.triangles().as_flattened().iter();
    for (corner, source) in corners.zip(triangles) {
        sources[*corner as usize] = *source;
    }
    sources
}

impl Raw {
    /// Writes a model that only has these triangles.
    ///
    /// Others only collide with them if there is a surface, which is the number that the game has for its name.
    pub(crate) fn write(
        &self,
        name: &str,
        triangles: &[[u32; 3]],
        surface: Option<i64>,
    ) -> Result<Vec<u8>, Error> {
        let used = triangles.as_flattened();
        let mesh = self.part.mesh.corners().part(used.iter().copied());
        let corners = self.corners.part(&sources(&mesh, used))?;
        let indices = mesh.triangles().as_flattened();
        let places = &mesh.corners().positions;
        let area = Area::around(places.iter().copied());

        // Both buffers are the only ones of their kind.
        let buffer = || object([("m_hBuffer", Int(0)), ("m_nBindOffsetBytes", Int(0))]);
        let call = object([
            ("m_nPrimitiveType", Text("RENDER_PRIM_TRIANGLES")),
            ("m_nBaseVertex", Int(0)),
            ("m_nVertexCount", Int(places.len() as i64)),
            ("m_nStartIndex", Int(0)),
            ("m_nIndexCount", Int(indices.len() as i64)),
            ("m_material", Text(&self.part.material)),
            ("m_vertexBuffers", List(vec![buffer()])),
            ("m_indexBuffer", buffer()),
        ]);
        let drawn = object([
            ("m_vMinBounds", place(area.low)),
            ("m_vMaxBounds", place(area.high)),
            ("m_drawCalls", List(vec![call])),
        ]);
        let drawn = kv3::write(&object([("m_sceneObjects", List(vec![drawn]))]));
        let buffers = Buffer::write(&corners, &Buffer::of_indices(indices));
        let physics = surface.map(|surface| {
            let form = object([
                ("m_Vertices", Blob(cast_slice(places))),
                ("m_Triangles", Blob(cast_slice(indices))),
            ]);
            let forms = object([("m_meshes", List(vec![object([("m_Mesh", form)])]))]);
            kv3::write(&object([
                ("m_parts", List(vec![object([("m_rnShape", forms)])])),
                ("m_surfacePropertyHashes", List(vec![Int(surface)])),
            ]))
        });
        let data = kv3::write(&object([("m_name", Text(name))]));

        // These are the numbers of the blocks in the file.
        let embedded = object([
            ("name", Text("piece")),
            ("mesh_index", Int(0)),
            ("data_block", Int(0)),
            ("vbib_block", Int(1)),
        ]);
        let mut control = vec![("embedded_meshes", List(vec![embedded]))];
        let mut blocks = vec![(*b"MDAT", &*drawn), (*b"MBUF", &buffers), (*b"DATA", &data)];
        if let Some(physics) = &physics {
            let number = Int(blocks.len() as i64);
            control.push(("embedded_physics", object([("phys_data_block", number)])));
            blocks.push((*b"PHYS", physics));
        }
        let control = kv3::write(&Object(control));
        blocks.push((*b"CTRL", &control));
        Ok(resource::write(&blocks))
    }
}

fn object<'a, const N: usize>(fields: [(&'a str, Data<'a>); N]) -> Data<'a> {
    Object(fields.into())
}

fn place(at: Vec3) -> Data<'static> {
    List(at.to_array().map(Float).into())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::model::buffer::tests::corners;

    /// Writes a model of a whole mesh.
    pub(crate) fn whole(mesh: &Mesh, material: &str, surface: Option<i64>) -> Vec<u8> {
        let raw = Raw {
            part: Part {
                mesh: mesh.clone(),
                material: material.to_owned(),
            },
            corners: corners(mesh),
        };
        raw.write("whole", mesh.triangles(), surface).unwrap()
    }
}
