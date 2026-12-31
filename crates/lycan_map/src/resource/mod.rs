//! Reads and writes the container that all compiled files of the game share, which is a list of blocks.

mod bytes;

use std::fs;
use std::mem::offset_of;
use std::ops::Range;
use std::path::Path;

use bytemuck::{Pod, Zeroable, bytes_of};
use serde_json::Value;

pub(crate) use self::bytes::{Reader, list_at, read_at, slice};
use crate::error::Error;

/// Is the only version of the container that the game reads.
const VERSION: u16 = 12;

/// Starts every compiled file.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct Head {
    /// Is where all blocks end.
    end: u32,
    /// Are those of the container, and of what is in it.
    versions: [u16; 2],
    /// Is where the list of blocks starts, counted from this number.
    list: u32,
    /// Is how many blocks there are.
    count: u32,
}

/// Describes a block in the list.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct Entry {
    kind: [u8; 4],
    /// Is where the block starts, counted from this number.
    start: u32,
    length: u32,
}

/// Starts the block with data that is not JSON.
#[repr(C, packed(4))]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct BlobHead {
    _counts: [u32; 2],
    _id: [u8; 16],
    _version: u32,
    /// Is where the first data starts in the block.
    start: u64,
    length: u32,
}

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
        let head: Head = read_at(&bytes, 0)?;
        let list = offset_of!(Head, list) + head.list as usize;
        let entries: Vec<Entry> = list_at(&bytes, list, head.count as usize)?;
        let mut blocks = Vec::with_capacity(entries.len());
        for (i, entry) in entries.iter().enumerate() {
            let at = list + i * size_of::<Entry>() + offset_of!(Entry, start);
            let start = at + entry.start as usize;
            let range = start..start + entry.length as usize;
            slice(&bytes, range.start, range.len())?;
            blocks.push((entry.kind, range));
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
        let start = read_at::<Head>(&self.bytes, 0)?.end as usize;
        self.bytes.get(start..).ok_or(Error::Short)
    }

    /// Returns the main block as JSON, which scenes, prefabs and the ground have.
    pub(crate) fn json(&self) -> Result<Value, Error> {
        Ok(serde_json::from_slice(
            self.block("DATA")?.trim_suffix(b"\0"),
        )?)
    }

    /// Returns the data that the game keeps next to the JSON, such as painted plants and the ground.
    pub(crate) fn blob(&self) -> Result<&[u8], Error> {
        let block = self.block("DBLO")?;
        let head: BlobHead = read_at(block, 0)?;
        let start = usize::try_from({ head.start }).map_err(|_| Error::Short)?;
        slice(block, start, head.length as usize)
    }
}

/// Writes a file with these blocks.
pub(crate) fn write(blocks: &[([u8; 4], &[u8])]) -> Vec<u8> {
    let list = size_of::<Head>();
    let mut start = list + blocks.len() * size_of::<Entry>();
    let length: usize = blocks.iter().map(|(_, block)| block.len()).sum();
    let head = Head {
        end: (start + length) as u32,
        versions: [VERSION, 0],
        list: (list - offset_of!(Head, list)) as u32,
        count: blocks.len() as u32,
    };
    let mut file = bytes_of(&head).to_vec();
    for (kind, block) in blocks {
        let at = file.len() + offset_of!(Entry, start);
        file.extend(bytes_of(&Entry {
            kind: *kind,
            start: (start - at) as u32,
            length: block.len() as u32,
        }));
        start += block.len();
    }
    blocks.iter().for_each(|(_, block)| file.extend(*block));
    file
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Tells tests whether to pack what they write, as the game does with most of it.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub(crate) enum Packing {
        Packed,
        Plain,
    }

    /// Builds a compiled file with these blocks, and something after them.
    pub(crate) fn file(blocks: &[(&str, &[u8])], rest: &[u8]) -> Vec<u8> {
        let kind = |kind: &str| kind.as_bytes().try_into().unwrap();
        let blocks = blocks.iter().map(|(name, block)| (kind(name), *block));
        let mut file = write(&blocks.collect::<Vec<_>>());
        file.extend(rest);
        file
    }

    /// Puts bytes into the block that keeps data next to JSON.
    pub(crate) fn wrap(blob: &[u8]) -> Vec<u8> {
        let head = BlobHead {
            start: size_of::<BlobHead>() as u64,
            length: blob.len() as u32,
            ..BlobHead::zeroed()
        };
        [bytes_of(&head), blob].concat()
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
        assert_eq!(Resource::new(bytes).unwrap().blob().unwrap(), b"plants");
    }
}
