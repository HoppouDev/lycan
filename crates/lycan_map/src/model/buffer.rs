//! Reads the vertices and indices of models from their buffers, and writes them.

use std::borrow::Cow;
use std::mem::offset_of;

use bytemuck::{
    AnyBitPattern, CheckedBitPattern, NoUninit, Pod, Zeroable, bytes_of, cast_slice, checked,
};
use glam::{Vec2, Vec3, Vec4};
use half::f16;

use crate::error::Error;
use crate::mesh::Corners;
use crate::resource::{list_at, read_at, slice};

/// Is more than any mesh has, so that a broken file can't take all of the memory.
const MOST: usize = 1 << 24;

/// Starts a block with buffers.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct Head {
    vertices: List,
    indices: List,
}

/// Says where a list of buffers is.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct List {
    /// Is counted from this number.
    start: u32,
    count: u32,
}

/// Describes a buffer.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct Entry {
    count: u32,
    /// Is how many bytes each one has, below bits that say how they are packed.
    size: u32,
    /// Is where the attributes start, counted from this number.
    attributes: u32,
    attribute_count: u32,
    /// Is where the data starts, counted from this number.
    data: u32,
    length: u32,
}

impl Entry {
    /// Has the bits with the size, because the length of the data tells whether it is packed.
    const SIZE: u32 = 0x3ff_ffff;
}

/// Describes a part of each vertex.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct Attribute {
    /// Ends with zeros.
    name: [u8; 32],
    /// Counts attributes with the same name.
    index: u32,
    format: u32,
    /// Is where it is in each vertex.
    offset: u32,
    _slots: [u32; 3],
}

impl Attribute {
    fn has_name(&self, name: &[u8]) -> bool {
        self.name.split(|byte| *byte == 0).next() == Some(name)
    }
}

/// Says how an attribute is written, with its number in `DXGI_FORMAT`.
#[repr(u32)]
#[derive(Clone, Copy, Debug, CheckedBitPattern, NoUninit)]
#[expect(dead_code, reason = "only the bytes of a file create most of them")]
enum Format {
    R32G32B32A32Float = 2,
    R32G32B32Float = 6,
    R32G32Float = 16,
    R10G10B10A2Uint = 24,
    R8G8B8A8Unorm = 28,
    R8G8B8A8Uint = 30,
    R16G16Float = 34,
}

/// Has the vertices or indices of a mesh.
#[derive(Clone, Debug)]
pub(super) struct Buffer<'a> {
    count: usize,
    /// Is how many bytes each one has.
    size: usize,
    attributes: Vec<Attribute>,
    data: Cow<'a, [u8]>,
}

impl<'a> Buffer<'a> {
    /// Returns all buffers of a block with vertices, and those with indices.
    pub(super) fn read_all(block: &'a [u8]) -> Result<[Vec<Self>; 2], Error> {
        let head: Head = read_at(block, 0)?;
        Ok([
            Buffer::read_list(block, offset_of!(Head, vertices), head.vertices)?,
            Buffer::read_list(block, offset_of!(Head, indices), head.indices)?,
        ])
    }

    /// Returns the buffers of a list that is described at a place in the block.
    fn read_list(block: &'a [u8], at: usize, list: List) -> Result<Vec<Self>, Error> {
        let start = at + offset_of!(List, start) + list.start as usize;
        let entries: Vec<Entry> = list_at(block, start, list.count as usize)?;
        let entries = entries.into_iter().enumerate();
        entries
            .map(|(i, entry)| Buffer::new(block, start + i * size_of::<Entry>(), entry))
            .collect()
    }

    /// Returns the buffer that is described at a place in the block.
    fn new(block: &'a [u8], at: usize, entry: Entry) -> Result<Self, Error> {
        let count = entry.count as usize;
        if count > MOST {
            return Err(Error::Unknown("buffer"));
        }
        let attributes = at + offset_of!(Entry, attributes) + entry.attributes as usize;
        let data = at + offset_of!(Entry, data) + entry.data as usize;
        Ok(Buffer {
            count,
            size: (entry.size & Entry::SIZE) as usize,
            attributes: list_at(block, attributes, entry.attribute_count as usize)?,
            data: slice(block, data, entry.length as usize)?.into(),
        })
    }

    /// Returns a buffer with the numbers of vertices.
    pub(super) fn of_indices(indices: &'a [u32]) -> Self {
        Buffer {
            count: indices.len(),
            size: size_of::<u32>(),
            attributes: Vec::new(),
            data: cast_slice(indices).into(),
        }
    }

    /// Returns a buffer with these vertices of this one in this order.
    pub(super) fn part(&self, numbers: &[u32]) -> Result<Buffer<'static>, Error> {
        let data = self.unpacked()?;
        let mut part = Vec::with_capacity(numbers.len() * self.size);
        for number in numbers {
            part.extend(slice(&data, *number as usize * self.size, self.size)?);
        }
        Ok(Buffer {
            count: numbers.len(),
            size: self.size,
            attributes: self.attributes.clone(),
            data: part.into(),
        })
    }

    /// Writes a block with one buffer of vertices and one of indices.
    pub(super) fn write(vertices: &Buffer, indices: &Buffer) -> Vec<u8> {
        // The attributes follow both entries, and then all data.
        let first = size_of::<Head>();
        let second = first + size_of::<Entry>();
        let attributes = second + size_of::<Entry>();
        let data = attributes + size_of_val(&*vertices.attributes);
        let list = |entry: usize, at: usize| List {
            start: (entry - at) as u32,
            count: 1,
        };
        let head = Head {
            vertices: list(first, offset_of!(Head, vertices)),
            indices: list(second, offset_of!(Head, indices)),
        };
        let entry = |buffer: &Buffer, at: usize, data: usize| Entry {
            count: buffer.count as u32,
            size: buffer.size as u32,
            attributes: (attributes - at - offset_of!(Entry, attributes)) as u32,
            attribute_count: buffer.attributes.len() as u32,
            data: (data - at - offset_of!(Entry, data)) as u32,
            length: buffer.data.len() as u32,
        };
        [
            bytes_of(&head),
            bytes_of(&entry(vertices, first, data)),
            bytes_of(&entry(indices, second, data + vertices.data.len())),
            cast_slice(&vertices.attributes),
            &vertices.data,
            &indices.data,
        ]
        .concat()
    }

    /// Returns the same buffer with its data unpacked.
    pub(super) fn into_unpacked(self) -> Result<Self, Error> {
        let data = self.unpacked()?.into_owned().into();
        Ok(Buffer { data, ..self })
    }

    fn is_packed(&self) -> bool {
        self.data.len() != self.count * self.size
    }

    /// Returns the numbers of vertices.
    pub(super) fn indices(&self) -> Result<Vec<u32>, Error> {
        let broken = |_| Error::Unknown("index buffer");
        let widen = |indices: Vec<u16>| indices.into_iter().map(u32::from).collect();
        match (self.size, self.is_packed()) {
            (2, true) => {
                let indices = meshopt::decode_index_buffer(&self.data, self.count);
                indices.map(widen).map_err(broken)
            }
            (4, true) => meshopt::decode_index_buffer(&self.data, self.count).map_err(broken),
            (2, false) => list_at(&self.data, 0, self.count).map(widen),
            (4, false) => list_at(&self.data, 0, self.count),
            _ => Err(Error::Unknown("index buffer")),
        }
    }

    /// Returns the bytes of all vertices.
    fn unpacked(&self) -> Result<Cow<'_, [u8]>, Error> {
        match self.is_packed() {
            false => Ok(Cow::Borrowed(&*self.data)),
            true => unpack(&self.data, self.count, self.size).map(Cow::Owned),
        }
    }

    /// Returns the corners of triangles, without their bones.
    pub(super) fn vertices(&self) -> Result<Corners, Error> {
        let data = &*self.unpacked()?;
        let positions = match self.attribute(b"POSITION") {
            Some((Some(Format::R32G32B32Float), at)) => self.each(data, at, Vec3::from_array)?,
            Some(_) => return Err(Error::Unknown("position")),
            None => return Err(Error::Missing("position")),
        };
        let normals = match self.attribute(b"NORMAL") {
            Some((Some(Format::R10G10B10A2Uint), at)) => self.each(data, at, unfold)?,
            Some((Some(Format::R32G32B32Float), at)) => self.each(data, at, Vec3::from_array)?,
            _ => return Err(Error::Unknown("normal")),
        };
        let tangents = match (self.attribute(b"TANGENT"), self.attribute(b"NORMAL")) {
            (Some((Some(Format::R32G32B32A32Float), at)), _) => {
                self.each(data, at, Vec4::from_array)?
            }
            (None, Some((Some(Format::R10G10B10A2Uint), at))) => {
                self.each(data, at, unfold_tangent)?
            }
            _ => Vec::new(),
        };
        let uvs = match self.attribute(b"TEXCOORD") {
            Some((Some(Format::R16G16Float), at)) => {
                let widen = |uv: [f16; 2]| Vec2::from_array(uv.map(f16::to_f32));
                self.each(data, at, widen)?
            }
            Some((Some(Format::R32G32Float), at)) => self.each(data, at, Vec2::from_array)?,
            _ => vec![Vec2::ZERO; self.count],
        };
        let colors = match self.attribute(b"COLOR") {
            Some((Some(Format::R8G8B8A8Unorm), at)) => {
                let color = |bytes: [u8; 4]| Vec4::from_array(bytes.map(share));
                self.each(data, at, color)?
            }
            _ => Vec::new(),
        };
        Ok(Corners {
            positions,
            normals,
            tangents,
            uvs,
            colors,
            ..Corners::default()
        })
    }

    /// Returns whether bones move the corners.
    pub(super) fn has_bones(&self) -> bool {
        self.attribute(b"BLENDINDICES").is_some()
    }

    /// Adds which bones move each corner, and how much.
    pub(super) fn add_bones(&self, corners: &mut Corners) -> Result<(), Error> {
        let data = &*self.unpacked()?;
        corners.bones = match self.attribute(b"BLENDINDICES") {
            Some((Some(Format::R8G8B8A8Uint), at)) => {
                self.each(data, at, |bones: [u8; 4]| bones.map(u16::from))?
            }
            Some(_) => return Err(Error::Unknown("bones")),
            None => return Err(Error::Missing("bones")),
        };
        corners.weights = match self.attribute(b"BLENDWEIGHT") {
            Some((Some(Format::R8G8B8A8Unorm), at)) => {
                self.each(data, at, |weights: [u8; 4]| weights.map(share))?
            }
            Some(_) => return Err(Error::Unknown("weights")),
            // Such a mesh has a single bone.
            None => vec![[1.0, 0.0, 0.0, 0.0]; self.count],
        };
        Ok(())
    }

    /// Returns the format of an attribute, if it is a known one, and where it is in each vertex.
    fn attribute(&self, name: &[u8]) -> Option<(Option<Format>, usize)> {
        // Only the first of several attributes with the same name is needed.
        let mut attributes = self.attributes.iter();
        let attribute =
            attributes.find(|attribute| attribute.index == 0 && attribute.has_name(name))?;
        let format = checked::try_cast(attribute.format).ok();
        Some((format, attribute.offset as usize))
    }

    /// Reads what is at the same place in each vertex.
    fn each<T: AnyBitPattern, U>(
        &self,
        data: &[u8],
        at: usize,
        convert: impl Fn(T) -> U,
    ) -> Result<Vec<U>, Error> {
        let places = (0..self.count).map(|i| i * self.size + at);
        places.map(|at| read_at(data, at).map(&convert)).collect()
    }
}

/// Returns a byte as a number from 0 to 1.
fn share(byte: u8) -> f32 {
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

/// Unfolds the direction of the texture, which follows the normal as an angle and a side.
fn unfold_tangent(packed: u32) -> Vec4 {
    let normal = unfold(packed);
    let folded = (packed >> 20 & 1023) as f32 / 1023.0;
    let half = (folded - 0.5).signum();
    let x = -half * 4.0 * folded + 1.0 + half * 2.0;
    let on_plane = Vec2::new(x, half * (1.0 - x.abs())).normalize_or(Vec2::X);
    // These are two directions across the normal, which the game finds without a branch.
    let sign = 1.0_f32.copysign(normal.z);
    let a = -1.0 / (sign + normal.z);
    let b = normal.x * normal.y * a;
    let first = Vec3::new(
        1.0 + sign * normal.x * normal.x * a,
        sign * b,
        -sign * normal.x,
    );
    let second = Vec3::new(b, sign + normal.y * normal.y * a, -normal.y);
    let side = if packed >> 30 > 1 { 1.0 } else { -1.0 };
    (first * on_plane.x + second * on_plane.y).extend(side)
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
pub(super) mod tests {
    use super::*;
    use crate::mesh::Mesh;
    use crate::mesh::tests::tube;
    use crate::resource::tests::Packing;

    fn attribute(name: &str, format: Format, offset: u32) -> Attribute {
        let mut attribute = Attribute {
            format: format as u32,
            offset,
            ..Attribute::zeroed()
        };
        attribute.name[..name.len()].copy_from_slice(name.as_bytes());
        attribute
    }

    /// Writes the vertices and indices of a square.
    pub(in crate::model) fn square(packing: Packing, indices: [u16; 6]) -> Vec<u8> {
        let corners = [[0.0_f32, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]];
        // This normal is in the middle of the square, so it looks up.
        let normal = 512_u32 | 512 << 10 | 512 << 20 | 3 << 30;
        let vertices = corners.map(|[x, y]| -> [[u8; 4]; 7] {
            let [u, v] = [x, y].map(|side| f16::from_f32(side).to_le_bytes());
            // The first bone holds the right side, and a fifth of the corner next to it.
            let (bones, weights) = match (x, y) {
                (1.0, _) => ([0; 4], [255, 0, 0, 0]),
                (_, 1.0) => ([0, 1, 0, 0], [51, 204, 0, 0]),
                _ => ([1, 0, 0, 0], [255, 0, 0, 0]),
            };
            [
                x.to_le_bytes(),
                y.to_le_bytes(),
                [0; 4],
                normal.to_le_bytes(),
                [u[0], u[1], v[0], v[1]],
                bones,
                weights,
            ]
        });
        let (vertex_data, index_data) = match packing {
            Packing::Packed => (
                meshopt::encode_vertex_buffer(&vertices).unwrap(),
                meshopt::encode_index_buffer(&indices.map(u32::from), 4).unwrap(),
            ),
            Packing::Plain => (
                vertices.as_flattened().as_flattened().to_vec(),
                cast_slice(&indices).to_vec(),
            ),
        };
        let attributes = [
            attribute("POSITION", Format::R32G32B32Float, 0),
            attribute("NORMAL", Format::R10G10B10A2Uint, 12),
            attribute("TEXCOORD", Format::R16G16Float, 16),
            attribute("BLENDINDICES", Format::R8G8B8A8Uint, 20),
            attribute("BLENDWEIGHT", Format::R8G8B8A8Unorm, 24),
        ];
        let buffer = |count, size, attributes: &[Attribute], data: Vec<u8>| Buffer {
            count,
            size,
            attributes: attributes.to_vec(),
            data: data.into(),
        };
        let vertices = buffer(4, 28, &attributes, vertex_data);
        Buffer::write(&vertices, &buffer(6, 2, &[], index_data))
    }

    /// Returns the corners of a mesh, each of which also has its number in a second texture.
    pub(in crate::model) fn corners(mesh: &Mesh) -> Buffer<'static> {
        let corners = mesh.corners();
        let data = (0..corners.positions.len()).flat_map(|i| {
            let [at, normal] = [corners.positions[i], corners.normals[i]];
            let uv = corners.uvs[i];
            let second = [i as f32, 0.5];
            [
                &at.to_array()[..],
                &normal.to_array(),
                &uv.to_array(),
                &second,
            ]
            .concat()
        });
        let second = Attribute {
            index: 1,
            ..attribute("TEXCOORD", Format::R32G32Float, 32)
        };
        Buffer {
            count: corners.positions.len(),
            size: 40,
            attributes: vec![
                attribute("POSITION", Format::R32G32B32Float, 0),
                attribute("NORMAL", Format::R32G32B32Float, 12),
                second,
                attribute("TEXCOORD", Format::R32G32Float, 24),
            ],
            data: cast_slice(&data.collect::<Vec<f32>>()).to_vec().into(),
        }
    }

    #[test]
    fn a_part_keeps_everything_of_its_corners() {
        let mesh = tube(5, 2.0, 1.0);
        let buffer = corners(&mesh);
        let numbers = [7, 2, 4];
        let block = Buffer::write(
            &buffer.part(&numbers).unwrap(),
            &Buffer::of_indices(&[2, 0, 1]),
        );
        let [vertices, indices] = Buffer::read_all(&block).unwrap();
        assert_eq!(indices[0].indices().unwrap(), [2, 0, 1]);
        let attributes: &[u8] = cast_slice(&vertices[0].attributes);
        assert_eq!(attributes, cast_slice::<_, u8>(&buffer.attributes));
        let (size, all) = (buffer.size, &buffer.data);
        let expected = numbers.map(|number| &all[number as usize * size..][..size]);
        assert_eq!(*vertices[0].data, expected.concat());
        // The second texture is no reason to read the wrong one.
        let expected = numbers.map(|number| mesh.corners().uvs[number as usize]);
        assert_eq!(vertices[0].vertices().unwrap().uvs, expected);
        assert!(buffer.part(&[99]).is_err());
    }

    #[test]
    fn a_mesh_without_weights_follows_one_bone() {
        let bytes = square(Packing::Packed, [0, 1, 3, 0, 3, 2]);
        let [mut vertices, _] = Buffer::read_all(&bytes).unwrap();
        let attributes = &mut vertices[0].attributes;
        attributes.retain(|attribute| !attribute.has_name(b"BLENDWEIGHT"));
        let mut corners = vertices[0].vertices().unwrap();
        vertices[0].add_bones(&mut corners).unwrap();
        assert_eq!(corners.weights, [[1.0, 0.0, 0.0, 0.0]; 4]);
    }
}
