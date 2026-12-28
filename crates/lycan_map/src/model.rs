//! Reads the meshes of models.

use glam::{Vec2, Vec3, Vec4};
use serde_json::Value;

use crate::kv3;
use crate::resource::{Error, Resource, array_at, f32_at, slice, u16_at, u32_at};

/// Is a list of triangles with one material.
///
/// Places are in inches with z up, like everything in the game.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    /// Are the places of all corners.
    pub positions: Vec<Vec3>,
    /// Are the directions away from the surface at each corner.
    pub normals: Vec<Vec3>,
    /// Are the places in the texture.
    pub uvs: Vec<Vec2>,
    /// Are linear colors that are multiplied with the texture, or nothing.
    pub colors: Vec<Vec4>,
    /// Has three corners for each triangle, which are counterclockwise from outside.
    pub indices: Vec<u32>,
}

impl Mesh {
    /// Adds a corner of another mesh, and returns its number.
    pub(crate) fn push(&mut self, from: &Mesh, corner: usize) -> u32 {
        self.positions.push(from.positions[corner]);
        self.normals.push(from.normals[corner]);
        self.uvs.push(from.uvs[corner]);
        self.colors.extend(from.colors.get(corner));
        self.positions.len() as u32 - 1
    }

    /// Returns a mesh with only these triangles of another one.
    pub(crate) fn part(&self, indices: impl IntoIterator<Item = u32>) -> Mesh {
        let mut numbers = vec![u32::MAX; self.positions.len()];
        let mut part = Mesh::default();
        for index in indices {
            let number = &mut numbers[index as usize];
            if *number == u32::MAX {
                *number = part.push(self, index as usize);
            }
            part.indices.push(*number);
        }
        part
    }

    /// Adds everything from another mesh.
    pub(crate) fn append(&mut self, other: &Mesh) {
        let first = self.positions.len() as u32;
        self.positions.extend(&other.positions);
        self.normals.extend(&other.normals);
        self.uvs.extend(&other.uvs);
        self.colors.extend(&other.colors);
        self.indices
            .extend(other.indices.iter().map(|index| first + index));
    }

    /// Returns how many triangles there are.
    #[must_use]
    pub fn len(&self) -> usize {
        self.indices.len() / 3
    }

    /// Returns whether there is nothing to draw.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }
}

/// Is everything in a model that has the same material.
#[derive(Debug)]
pub(crate) struct Part {
    pub(crate) mesh: Mesh,
    pub(crate) material: String,
}

/// Reads the most detailed form of a model.
pub(crate) fn read(file: &Resource) -> Result<Vec<Part>, Error> {
    // Models with a single form have no masks.
    let data = kv3::read(file.block("DATA")?)?;
    let masks = data["m_refLODGroupMasks"].as_array();
    let is_shown = |i: usize| {
        let mask = masks.and_then(|masks| masks.get(i)?.as_u64());
        mask.is_none_or(|mask| mask & 1 == 1)
    };
    let mut parts = Vec::new();
    let meshes = file.blocks("MDAT").zip(file.blocks("MBUF")).enumerate();
    for (_, (data, buffers)) in meshes.filter(|(i, _)| is_shown(*i)) {
        let data = kv3::read(data)?;
        let vertices = buffers_at(buffers, 0)?;
        let vertices: Vec<Mesh> = vertices
            .iter()
            .map(Buffer::vertices)
            .collect::<Result<_, _>>()?;
        let indices = buffers_at(buffers, 8)?;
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
fn part(call: &Value, vertices: &[Mesh], indices: &[Vec<u32>]) -> Result<Part, Error> {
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

/// Is how many bytes a buffer has in the list of buffers.
const BUFFER: usize = 24;
/// Is how many bytes the description of an attribute has.
const ATTRIBUTE: usize = 56;
/// Is more than any mesh has, so that a broken file can't take all of the memory.
const MOST: usize = 1 << 24;

/// Has the vertices or indices of a mesh.
struct Buffer<'a> {
    count: usize,
    /// Is how many bytes each one has.
    size: usize,
    /// Has the name, format and offset of each attribute.
    attributes: Vec<(&'a [u8], u32, usize)>,
    data: &'a [u8],
}

/// Returns the buffers in the list that starts at a place in the head of a block.
fn buffers_at(block: &[u8], head: usize) -> Result<Vec<Buffer<'_>>, Error> {
    // Places are counted from where they are written.
    let list = head + u32_at(block, head)? as usize;
    let mut buffers = Vec::new();
    for i in 0..u32_at(block, head + 4)? as usize {
        let at = list + i * BUFFER;
        let number = |offset| Ok::<_, Error>(u32_at(block, at + offset)? as usize);
        let count = number(0)?;
        if count > MOST {
            return Err(Error::Unknown("buffer"));
        }
        let mut attributes = Vec::new();
        for i in 0..number(12)? {
            let entry = slice(block, at + 8 + number(8)? + i * ATTRIBUTE, ATTRIBUTE)?;
            let name = entry[..32]
                .split(|byte| *byte == 0)
                .next()
                .unwrap_or_default();
            // Only the first of several attributes with the same name is needed.
            if u32_at(entry, 32)? == 0 {
                attributes.push((name, u32_at(entry, 36)?, u32_at(entry, 40)? as usize));
            }
        }
        buffers.push(Buffer {
            count,
            // The highest bits say how it is packed, which its length tells as well.
            size: number(4)? & 0x3ff_ffff,
            attributes,
            data: slice(block, at + 16 + number(16)?, number(20)?)?,
        });
    }
    Ok(buffers)
}

impl Buffer<'_> {
    fn is_packed(&self) -> bool {
        self.data.len() != self.count * self.size
    }

    fn indices(&self) -> Result<Vec<u32>, Error> {
        let broken = |_| Error::Unknown("index buffer");
        match (self.size, self.is_packed()) {
            (2, true) => {
                let indices = meshopt::decode_index_buffer::<u16>(self.data, self.count);
                Ok(indices
                    .map_err(broken)?
                    .into_iter()
                    .map(u32::from)
                    .collect())
            }
            (4, true) => meshopt::decode_index_buffer(self.data, self.count).map_err(broken),
            (2, false) => (0..self.count)
                .map(|i| u16_at(self.data, 2 * i).map(u32::from))
                .collect(),
            (4, false) => (0..self.count).map(|i| u32_at(self.data, 4 * i)).collect(),
            _ => Err(Error::Unknown("index buffer")),
        }
    }

    fn vertices(&self) -> Result<Mesh, Error> {
        let unpacked;
        let data = match self.is_packed() {
            false => self.data,
            true => {
                unpacked = unpack(self.data, self.count, self.size)?;
                &unpacked
            }
        };
        let find = |name: &[u8]| self.attributes.iter().find(|attribute| attribute.0 == name);
        let places = |name| {
            let (_, format, offset) = *find(name)?;
            Some((format, (0..self.count).map(move |i| i * self.size + offset)))
        };
        let mut mesh = Mesh::default();
        let (R32G32B32_FLOAT, at) = places(b"POSITION").ok_or(Error::Missing("position"))? else {
            return Err(Error::Unknown("position"));
        };
        mesh.positions = at.map(|at| vec3_at(data, at)).collect::<Result<_, _>>()?;
        mesh.normals = match places(b"NORMAL") {
            Some((R10G10B10A2_UINT, at)) => at
                .map(|at| u32_at(data, at).map(unfold))
                .collect::<Result<_, _>>()?,
            Some((R32G32B32_FLOAT, at)) => {
                at.map(|at| vec3_at(data, at)).collect::<Result<_, _>>()?
            }
            _ => return Err(Error::Unknown("normal")),
        };
        mesh.uvs = match places(b"TEXCOORD") {
            Some((R16G16_FLOAT, at)) => {
                at.map(|at| half2_at(data, at)).collect::<Result<_, _>>()?
            }
            Some((R32G32_FLOAT, at)) => {
                let uvs = at.map(|at| Ok(Vec2::new(f32_at(data, at)?, f32_at(data, at + 4)?)));
                uvs.collect::<Result<_, Error>>()?
            }
            _ => vec![Vec2::ZERO; self.count],
        };
        if let Some((R8G8B8A8_UNORM, at)) = places(b"COLOR") {
            let colors = at.map(|at| Ok(Vec4::from_array(array_at(data, at)?.map(share))));
            mesh.colors = colors.collect::<Result<_, Error>>()?;
        }
        Ok(mesh)
    }
}

// These are numbers of `DXGI_FORMAT`.
const R32G32B32_FLOAT: u32 = 6;
const R32G32_FLOAT: u32 = 16;
const R10G10B10A2_UINT: u32 = 24;
const R8G8B8A8_UNORM: u32 = 28;
const R16G16_FLOAT: u32 = 34;

fn vec3_at(bytes: &[u8], at: usize) -> Result<Vec3, Error> {
    let bytes: [u8; 12] = array_at(bytes, at)?;
    let [x, y, z] = [0, 4, 8].map(|at| f32_at(&bytes, at).unwrap_or(0.0));
    Ok(Vec3::new(x, y, z))
}

fn half2_at(bytes: &[u8], at: usize) -> Result<Vec2, Error> {
    let half = |at| {
        u16_at(bytes, at)
            .map(half::f16::from_bits)
            .map(half::f16::to_f32)
    };
    Ok(Vec2::new(half(at)?, half(at + 2)?))
}

/// Returns a byte as a number from 0 to 1.
pub(crate) fn share(byte: u8) -> f32 {
    f32::from(byte) / 255.0
}

/// Unfolds a normal from the square onto which the sphere of all directions was folded.
fn unfold(packed: u32) -> Vec3 {
    let side = |bits: u32| (bits & 1023) as f32 / 1023.0 * 2.0 - 1.0;
    let (x, y) = (side(packed), side(packed >> 10));
    let z = 1.0 - x.abs() - y.abs();
    // The lower half of the sphere is in the corners.
    let fold = (-z).clamp(0.0, 1.0);
    let open = |side: f32| side - fold.copysign(side);
    Vec3::new(open(x), open(y), z).normalize_or(Vec3::Z)
}

/// Unpacks vertices, whose size the library needs as a type.
fn unpack(data: &[u8], count: usize, size: usize) -> Result<Vec<u8>, Error> {
    fn sized<const WORDS: usize>(data: &[u8], count: usize) -> Result<Vec<u8>, Error>
    where
        [[u8; 4]; WORDS]: Default,
    {
        let vertices = meshopt::decode_vertex_buffer::<[[u8; 4]; WORDS]>(data, count);
        let vertices = vertices.map_err(|_| Error::Unknown("vertex buffer"))?;
        Ok(vertices.as_flattened().as_flattened().to_vec())
    }
    match size {
        12 => sized::<3>(data, count),
        16 => sized::<4>(data, count),
        20 => sized::<5>(data, count),
        24 => sized::<6>(data, count),
        28 => sized::<7>(data, count),
        32 => sized::<8>(data, count),
        36 => sized::<9>(data, count),
        40 => sized::<10>(data, count),
        44 => sized::<11>(data, count),
        48 => sized::<12>(data, count),
        52 => sized::<13>(data, count),
        56 => sized::<14>(data, count),
        60 => sized::<15>(data, count),
        64 => sized::<16>(data, count),
        _ => Err(Error::Unknown("vertex buffer")),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::kv3::tests::write;
    use crate::resource::tests::file;

    /// Writes one buffer with its description, at the place where the block has it.
    fn buffer(
        at: usize,
        count: u32,
        size: u32,
        attributes: &[(&str, u32, u32)],
        data: &[u8],
    ) -> Vec<u8> {
        let mut described = Vec::new();
        for (name, format, offset) in attributes {
            let mut entry = name.as_bytes().to_vec();
            entry.resize(36, 0);
            entry.extend(format.to_le_bytes());
            entry.extend(offset.to_le_bytes());
            entry.resize(ATTRIBUTE, 0);
            described.extend(entry);
        }
        // The descriptions and the data follow both entries of the block.
        let rest = (HEAD + 2 * BUFFER - at) as u32;
        let (first, count_of) = (rest - 8, attributes.len() as u32);
        let data_at = rest - 16 + described.len() as u32;
        let head = [count, size, first, count_of, data_at, data.len() as u32];
        let mut buffer: Vec<u8> = head.iter().flat_map(|n| n.to_le_bytes()).collect();
        buffer.extend(described);
        buffer.extend(data);
        buffer
    }

    /// Is how many bytes come before the entries.
    const HEAD: usize = 16;

    /// Writes a model with one square, whose second form has no buffers.
    fn model(is_packed: bool, indices: [u16; 6]) -> Vec<u8> {
        let corners = [[0.0_f32, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]];
        let mut vertices: Vec<[[u8; 4]; 5]> = Vec::new();
        for [x, y] in corners {
            // This normal is in the middle of the square, so it looks up.
            let normal = 512_u32 | 512 << 10;
            let uv = [x, y]
                .map(|side| half::f16::from_f32(side).to_le_bytes())
                .concat();
            let uv = [uv[0], uv[1], uv[2], uv[3]];
            vertices.push([
                x.to_le_bytes(),
                y.to_le_bytes(),
                [0; 4],
                normal.to_le_bytes(),
                uv,
            ]);
        }
        let raw = vertices.as_flattened().as_flattened().to_vec();
        let list = indices.map(u16::to_le_bytes).concat();
        let wide = indices.map(u32::from);
        let (vertices, indices) = match is_packed {
            true => (
                meshopt::encode_vertex_buffer(&vertices).unwrap(),
                meshopt::encode_index_buffer(&wide, 4).unwrap(),
            ),
            false => (raw, list),
        };
        let attributes = [
            ("POSITION", R32G32B32_FLOAT, 0),
            ("NORMAL", R10G10B10A2_UINT, 12),
            ("TEXCOORD", R16G16_FLOAT, 16),
        ];
        let first = buffer(HEAD, 4, 20, &attributes, &vertices);
        let mut second = buffer(HEAD + BUFFER, 6, 2, &[], &indices);
        // What follows the first entry moves the data of the second one.
        let moved = (HEAD + BUFFER - HEAD) as u32;
        let extra = (first.len() - BUFFER) as u32;
        let data_at = moved - 16 + extra;
        second[16..20].copy_from_slice(&data_at.to_le_bytes());
        let mut block: Vec<u8> = [HEAD as u32, 1, (HEAD + BUFFER - 8) as u32, 1]
            .iter()
            .flat_map(|n| n.to_le_bytes())
            .collect();
        block.extend(&first[..BUFFER]);
        block.extend(&second[..BUFFER]);
        block.extend(&first[BUFFER..]);
        block.extend(&second[BUFFER..]);
        let data = json!({ "m_refLODGroupMasks": [1, 2] });
        let mesh = json!({ "m_sceneObjects": [{ "m_drawCalls": [{
            "m_vertexBuffers": [{ "m_hBuffer": 0 }], "m_indexBuffer": { "m_hBuffer": 0 },
            "m_nStartIndex": 0, "m_nIndexCount": 6, "m_nBaseVertex": 0, "m_material": "a.vmat",
        }] }] });
        file(
            &[
                ("DATA", &write(&data, true)),
                ("MDAT", &write(&mesh, true)),
                ("MBUF", &block),
                ("MDAT", b"broken"),
                ("MBUF", b"broken"),
            ],
            b"",
        )
    }

    #[test]
    fn reads_only_the_most_detailed_form() {
        for is_packed in [false, true] {
            let file = Resource::new(model(is_packed, [0, 1, 3, 0, 3, 2])).unwrap();
            let parts = read(&file).unwrap();
            assert_eq!(parts.len(), 1);
            let mesh = &parts[0].mesh;
            assert_eq!((parts[0].material.as_str(), mesh.len()), ("a.vmat", 2));
            for corner in &mesh.indices {
                let corner = *corner as usize;
                assert_eq!(mesh.positions[corner].truncate(), mesh.uvs[corner]);
                assert!(mesh.normals[corner].abs_diff_eq(Vec3::Z, 0.01));
            }
        }
    }

    #[test]
    fn rejects_corners_that_are_missing() {
        let file = Resource::new(model(false, [0, 1, 3, 0, 3, 4])).unwrap();
        assert!(matches!(read(&file), Err(Error::Short)));
    }
}
