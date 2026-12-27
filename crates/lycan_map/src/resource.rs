//! Reads the container that all compiled files of the game share, which is a list of blocks.

use std::fs;
use std::io;
use std::ops::Range;
use std::path::Path;

/// Says why a file of the game can't be used.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Says that the file can't be read from the disk.
    #[error("the file can't be read")]
    Read(#[from] io::Error),
    /// Says that the file ends before something that it points to.
    #[error("the file ends too early")]
    Short,
    /// Says that a part is missing.
    #[error("there is no {0}")]
    Missing(&'static str),
    /// Says that a part has a form that this crate doesn't know.
    #[error("the {0} has an unknown form")]
    Unknown(&'static str),
    /// Says that text in the file is no valid JSON.
    #[error("the text is invalid")]
    Text(#[from] serde_json::Error),
}

/// Is how many bytes a block of the container has in the list of blocks.
const ENTRY: usize = 12;

/// Holds a compiled file with the places of its blocks.
#[derive(Debug)]
pub(crate) struct Resource {
    bytes: Vec<u8>,
    blocks: Vec<([u8; 4], Range<usize>)>,
}

impl Resource {
    pub(crate) fn open(path: &Path) -> Result<Self, Error> {
        Resource::new(fs::read(path)?)
    }

    pub(crate) fn new(bytes: Vec<u8>) -> Result<Self, Error> {
        let list = 8 + u32_at(&bytes, 8)? as usize;
        let count = u32_at(&bytes, 12)? as usize;
        let mut blocks = Vec::new();
        for i in 0..count {
            let entry = list + i * ENTRY;
            let kind = array_at(&bytes, entry)?;
            let start = entry + 4 + u32_at(&bytes, entry + 4)? as usize;
            let range = start..start + u32_at(&bytes, entry + 8)? as usize;
            slice(&bytes, range.start, range.len())?;
            blocks.push((kind, range));
        }
        Ok(Resource { bytes, blocks })
    }

    /// Returns all blocks of a kind, in the order of the file.
    pub(crate) fn blocks(&self, kind: &'static str) -> impl Iterator<Item = &[u8]> {
        let blocks = self.blocks.iter();
        let blocks = blocks.filter(move |(name, _)| name == kind.as_bytes());
        blocks.map(|(_, range)| &self.bytes[range.clone()])
    }

    /// Returns the first block of a kind.
    pub(crate) fn block(&self, kind: &'static str) -> Result<&[u8], Error> {
        self.blocks(kind).next().ok_or(Error::Missing(kind))
    }

    /// Returns what follows after all blocks, which only textures have.
    pub(crate) fn rest(&self) -> Result<&[u8], Error> {
        let start = u32_at(&self.bytes, 0)? as usize;
        self.bytes.get(start..).ok_or(Error::Short)
    }

    /// Returns the main block as JSON, which scenes, prefabs and the ground have.
    pub(crate) fn json(&self) -> Result<serde_json::Value, Error> {
        Ok(serde_json::from_slice(
            self.block("DATA")?.trim_suffix(b"\0"),
        )?)
    }
}

/// Returns a part of a file.
pub(crate) fn slice(bytes: &[u8], at: usize, length: usize) -> Result<&[u8], Error> {
    let end = at.checked_add(length).ok_or(Error::Short)?;
    bytes.get(at..end).ok_or(Error::Short)
}

/// Returns bytes at a place in a file.
pub(crate) fn array_at<const N: usize>(bytes: &[u8], at: usize) -> Result<[u8; N], Error> {
    let found = bytes.get(at..).and_then(<[u8]>::first_chunk);
    found.copied().ok_or(Error::Short)
}

pub(crate) fn u32_at(bytes: &[u8], at: usize) -> Result<u32, Error> {
    array_at(bytes, at).map(u32::from_le_bytes)
}

pub(crate) fn u16_at(bytes: &[u8], at: usize) -> Result<u16, Error> {
    array_at(bytes, at).map(u16::from_le_bytes)
}

pub(crate) fn f32_at(bytes: &[u8], at: usize) -> Result<f32, Error> {
    array_at(bytes, at).map(f32::from_le_bytes)
}

/// Reads a file from its start to its end.
#[derive(Debug)]
pub(crate) struct Reader<'a> {
    rest: &'a [u8],
}

impl<'a> Reader<'a> {
    pub(crate) fn new(bytes: &'a [u8]) -> Self {
        Reader { rest: bytes }
    }

    pub(crate) fn take(&mut self, length: usize) -> Result<&'a [u8], Error> {
        let (taken, rest) = self.rest.split_at_checked(length).ok_or(Error::Short)?;
        self.rest = rest;
        Ok(taken)
    }

    pub(crate) fn u32(&mut self) -> Result<u32, Error> {
        u32_at(self.take(4)?, 0)
    }

    pub(crate) fn f32s<const N: usize>(&mut self) -> Result<[f32; N], Error> {
        let bytes = self.take(4 * N)?;
        let mut all = [0.0; N];
        for (i, value) in all.iter_mut().enumerate() {
            *value = f32_at(bytes, 4 * i)?;
        }
        Ok(all)
    }

    /// Reads text that ends with a zero.
    pub(crate) fn line(&mut self) -> Result<String, Error> {
        let length = self.rest.iter().position(|byte| *byte == 0);
        let text = self.take(length.ok_or(Error::Short)?)?;
        self.take(1)?;
        Ok(String::from_utf8_lossy(text).into_owned())
    }

    /// Reads text that starts with its length.
    pub(crate) fn text(&mut self) -> Result<&'a str, Error> {
        let length = self.u32()? as usize;
        str::from_utf8(self.take(length)?).map_err(|_| Error::Unknown("name"))
    }
}

/// Is the most by which LZ4 can shrink something, so a larger size can only be wrong.
const MOST_PACKED: usize = 255;

/// Unpacks LZ4 to a known size.
pub(crate) fn unpack(packed: &[u8], size: usize) -> Result<Vec<u8>, Error> {
    if size > packed.len().saturating_mul(MOST_PACKED) {
        return Err(Error::Unknown("packed part"));
    }
    let mut unpacked = vec![0; size];
    match lz4_flex::block::decompress_into(packed, &mut unpacked) {
        Ok(length) if length == size => Ok(unpacked),
        _ => Err(Error::Unknown("packed part")),
    }
}

/// Returns the data that the game keeps next to the JSON, such as painted plants and the ground.
pub(crate) fn blob(file: &Resource) -> Result<&[u8], Error> {
    let block = file.block("DBLO")?;
    // The first entry follows two numbers, and starts with an id and a version.
    let entry = 8 + 16 + 4;
    let at = u64::from_le_bytes(array_at(block, entry)?);
    let at = usize::try_from(at).map_err(|_| Error::Short)?;
    slice(block, at, u32_at(block, entry + 8)? as usize)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Builds a compiled file with these blocks, and something after them.
    pub(crate) fn file(blocks: &[(&str, &[u8])], rest: &[u8]) -> Vec<u8> {
        let list = 16;
        let mut data = Vec::new();
        let mut entries = Vec::new();
        for (i, (kind, block)) in blocks.iter().enumerate() {
            let start = list + blocks.len() * ENTRY + data.len();
            let offset = start - (list + i * ENTRY + 4);
            entries.extend_from_slice(kind.as_bytes());
            entries.extend_from_slice(&(offset as u32).to_le_bytes());
            entries.extend_from_slice(&(block.len() as u32).to_le_bytes());
            data.extend_from_slice(block);
        }
        let size = (list + entries.len() + data.len()) as u32;
        let head = [size, 0, 8, blocks.len() as u32];
        let head = head.iter().flat_map(|number| number.to_le_bytes());
        head.chain(entries)
            .chain(data)
            .chain(rest.iter().copied())
            .collect()
    }

    /// Puts bytes into the block that keeps data next to JSON.
    pub(crate) fn wrap(blob: &[u8]) -> Vec<u8> {
        let mut block = vec![0; 8 + 16 + 4];
        block.extend_from_slice(&40_u64.to_le_bytes());
        block.extend_from_slice(&(blob.len() as u32).to_le_bytes());
        block.extend_from_slice(blob);
        block
    }

    #[test]
    fn finds_blocks_and_what_follows_them() {
        let bytes = file(
            &[("DATA", b"{\"a\":1}\0"), ("MBUF", b"x"), ("MBUF", b"yz")],
            b"end",
        );
        let resource = Resource::new(bytes).unwrap();
        assert_eq!(resource.json().unwrap()["a"], 1);
        assert_eq!(
            resource.blocks("MBUF").collect::<Vec<_>>(),
            [b"x".as_slice(), b"yz"]
        );
        assert_eq!(resource.rest().unwrap(), b"end");
        assert!(matches!(
            resource.block("NONE"),
            Err(Error::Missing("NONE"))
        ));
    }

    #[test]
    fn rejects_a_file_that_ends_too_early() {
        let bytes = file(&[("DATA", b"12345678")], b"");
        for length in 0..bytes.len() {
            assert!(
                Resource::new(bytes[..length].to_vec()).is_err(),
                "{length} bytes"
            );
        }
    }

    #[test]
    fn finds_the_blob() {
        let bytes = file(&[("DBLO", &wrap(b"plants"))], b"");
        assert_eq!(blob(&Resource::new(bytes).unwrap()).unwrap(), b"plants");
    }

    #[test]
    fn unpacks_only_to_the_right_size() {
        let packed = lz4_flex::block::compress(&[7; 100]);
        assert_eq!(unpack(&packed, 100).unwrap(), [7; 100]);
        assert!(unpack(&packed, 101).is_err());
        assert!(unpack(&packed, usize::MAX).is_err());
    }
}
