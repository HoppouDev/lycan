//! Reads numbers and structs from the bytes of a file, all of which are in little-endian order.

use bytemuck::{AnyBitPattern, pod_read_unaligned};

use crate::error::Error;

/// Returns a part of a file.
pub(crate) fn slice(bytes: &[u8], at: usize, length: usize) -> Result<&[u8], Error> {
    let end = at.checked_add(length).ok_or(Error::Short)?;
    bytes.get(at..end).ok_or(Error::Short)
}

/// Returns the number or struct at a place in a file.
pub(crate) fn read_at<T: AnyBitPattern>(bytes: &[u8], at: usize) -> Result<T, Error> {
    slice(bytes, at, size_of::<T>()).map(pod_read_unaligned)
}

/// Returns the numbers or structs that follow each other from a place in a file on.
pub(crate) fn list_at<T: AnyBitPattern>(
    bytes: &[u8],
    at: usize,
    count: usize,
) -> Result<Vec<T>, Error> {
    let length = count.checked_mul(size_of::<T>()).ok_or(Error::Short)?;
    let parts = slice(bytes, at, length)?.chunks_exact(size_of::<T>());
    Ok(parts.map(pod_read_unaligned).collect())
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

    /// Reads a number or a struct.
    pub(crate) fn read<T: AnyBitPattern>(&mut self) -> Result<T, Error> {
        self.take(size_of::<T>()).map(pod_read_unaligned)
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
        let length = self.read::<u32>()? as usize;
        str::from_utf8(self.take(length)?).map_err(|_| Error::Unknown("name"))
    }
}
