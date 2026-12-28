//! Reads the two pictures of the ground, which are packed one after the other.

use std::io::Read;

use bytemuck::{AnyBitPattern, pod_read_unaligned};
use flate2::read::DeflateDecoder;

use crate::error::Error;
use crate::resource::Reader;

/// Has a number for each sample of the ground.
pub(super) struct Pictures {
    /// Are the heights, where the largest number is the highest place.
    pub(super) heights: Vec<u16>,
    /// Says what covers each sample.
    pub(super) cover: Vec<u32>,
}

impl Pictures {
    /// Reads pictures with this many samples.
    pub(super) fn read(blob: &[u8], samples: usize) -> Result<Self, Error> {
        let mut reader = Reader::new(blob);
        let _version: u32 = reader.read()?;
        let (mut heights, mut cover) = (None, None);
        for _ in 0..reader.read::<u32>()? {
            let name = reader.text()?;
            let size = usize::from(reader.read::<u8>()?);
            let count = reader.read::<u32>()? as usize;
            let length = reader.read::<u32>()? as usize;
            let packed = reader.take(length)?;
            let is_whole = || match count == samples {
                true => Ok(()),
                false => Err(Error::Unknown("ground")),
            };
            match name {
                "heightmap" if size == size_of::<u16>() => {
                    is_whole()?;
                    heights = Some(inflate(packed, samples)?);
                }
                "splatmap" if size == size_of::<u32>() => {
                    is_whole()?;
                    cover = Some(inflate(packed, samples)?);
                }
                _ => {}
            }
        }
        Ok(Pictures {
            heights: heights.ok_or(Error::Missing("heightmap"))?,
            cover: cover.ok_or(Error::Missing("splatmap"))?,
        })
    }
}

/// Unpacks this many numbers.
fn inflate<T: AnyBitPattern>(packed: &[u8], count: usize) -> Result<Vec<T>, Error> {
    let size = count * size_of::<T>();
    let mut bytes = Vec::with_capacity(size);
    // Without the limit, a broken file could take all of the memory.
    DeflateDecoder::new(packed)
        .take(size as u64)
        .read_to_end(&mut bytes)?;
    if bytes.len() != size {
        return Err(Error::Short);
    }
    let numbers = bytes.chunks_exact(size_of::<T>());
    Ok(numbers.map(pod_read_unaligned).collect())
}
