//! Reads the colors of textures, which stay packed as the graphics card wants them.

use std::io::Read;

use ruzstd::decoding::StreamingDecoder;

use crate::resource::{Error, Resource, array_at, f32_at, u16_at, u32_at};

/// Is the most pixels on a side, because the running game needs the memory more.
const MOST: u32 = 1024;
/// Is the kind of extra data that tells how sizes are packed.
const PACKED: u32 = 4;
/// Says that sizes are packed with Zstandard.
const ZSTD: u32 = 2;

/// Says how pixels are packed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Format {
    /// Has 8 bytes for 16 pixels.
    Bc1,
    /// Has 16 bytes for 16 pixels.
    Bc3,
    /// Has 16 bytes for 16 pixels.
    Bc7,
    /// Has 4 bytes for each pixel.
    Rgba8,
}

impl Format {
    /// Returns how many bytes a picture of this size has.
    fn length(self, [width, height]: [u32; 2]) -> usize {
        let blocks = width.div_ceil(4) as usize * height.div_ceil(4) as usize;
        match self {
            Format::Bc1 => blocks * 8,
            Format::Bc3 | Format::Bc7 => blocks * 16,
            Format::Rgba8 => width as usize * height as usize * 4,
        }
    }
}

/// Is a texture with colors, whose values are not linear.
#[derive(Clone, Debug, PartialEq)]
pub struct Texture {
    /// Is how many pixels it has in each direction.
    pub size: [u32; 2],
    /// Says how its pixels are packed.
    pub format: Format,
    /// Is how many sizes it has, each half as large as the one before.
    pub levels: u32,
    /// Has all sizes, the largest first.
    pub data: Vec<u8>,
}

/// Returns the average color of a texture, which is linear.
pub(crate) fn average(file: &Resource) -> Result<[f32; 3], Error> {
    let head = file.block("DATA")?;
    Ok([f32_at(head, 4)?, f32_at(head, 8)?, f32_at(head, 12)?])
}

pub(crate) fn read(file: &Resource) -> Result<Texture, Error> {
    let head = file.block("DATA")?;
    let size = [u32::from(u16_at(head, 20)?), u32::from(u16_at(head, 22)?)];
    let [format, levels] = array_at(head, 26)?;
    let format = match format {
        1 => Format::Bc1,
        2 => Format::Bc3,
        4 => Format::Rgba8,
        20 => Format::Bc7,
        _ => return Err(Error::Unknown("texture")),
    };
    let most = size[0].max(size[1]);
    if u16_at(head, 24)? > 1 || levels == 0 || most.checked_shr(u32::from(levels) - 1) < Some(1) {
        return Err(Error::Unknown("texture"));
    }
    let levels = u32::from(levels);
    let sizes: Vec<[u32; 2]> = (0..levels)
        .map(|level| size.map(|side| (side >> level).max(1)))
        .collect();
    let lengths = lengths(head, levels)?;

    let first = sizes.iter().position(|size| size[0].max(size[1]) <= MOST);
    let first = first.unwrap_or(sizes.len() - 1);
    // The smallest size comes first in the file.
    let mut rest = file.rest()?;
    let mut pictures = Vec::with_capacity(sizes.len());
    for (level, size) in sizes.iter().enumerate().rev() {
        let length = format.length(*size);
        let packed = lengths.as_ref().map_or(length, |lengths| lengths[level]);
        let (picture, larger) = rest.split_at_checked(packed).ok_or(Error::Short)?;
        rest = larger;
        pictures.push((picture, length));
        if level == first {
            break;
        }
    }
    // Pixels are packed in squares of 4, which the graphics card wants the largest size to fill.
    let size = match format {
        Format::Rgba8 => sizes[first],
        _ => sizes[first].map(|side| side.next_multiple_of(4)),
    };
    let mut data = Vec::with_capacity(pictures.iter().map(|(_, length)| length).sum());
    let mut levels = 0;
    for (picture, length) in pictures.iter().rev() {
        // This only ends early for sides that are no power of 2.
        if format.length(size.map(|side| (side >> levels).max(1))) != *length {
            break;
        }
        // A size that would not get smaller is not packed.
        match picture.len() == *length {
            true => data.extend_from_slice(picture),
            false => unpack(picture, *length, &mut data)?,
        }
        levels += 1;
    }
    Ok(Texture {
        size,
        format,
        levels,
        data,
    })
}

/// Adds an unpacked picture to the end of others.
fn unpack(picture: &[u8], length: usize, data: &mut Vec<u8>) -> Result<(), Error> {
    let broken = |_| Error::Unknown("picture");
    let decoder = StreamingDecoder::new(picture).map_err(broken)?;
    let read = decoder.take(length as u64).read_to_end(data)?;
    (read == length).then_some(()).ok_or(Error::Short)
}

/// Returns how many bytes each size has in the file, or nothing when none is packed.
fn lengths(head: &[u8], levels: u32) -> Result<Option<Vec<usize>>, Error> {
    // Places are counted from where they are written.
    let list = 32 + u32_at(head, 32)? as usize;
    for i in 0..u32_at(head, 36)? as usize {
        let entry = list + i * 12;
        if u32_at(head, entry)? != PACKED {
            continue;
        }
        let extra = entry + 4 + u32_at(head, entry + 4)? as usize;
        match u32_at(head, extra)? {
            0 => return Ok(None),
            ZSTD => {}
            _ => return Err(Error::Unknown("texture")),
        }
        let sizes = extra + 4 + u32_at(head, extra + 4)? as usize;
        if u32_at(head, extra + 8)? < levels {
            return Err(Error::Short);
        }
        let length = |level| u32_at(head, sizes + 4 * level as usize);
        let lengths = (0..levels).map(|level| Ok(length(level)? as usize));
        return lengths.collect::<Result<_, _>>().map(Some);
    }
    Ok(None)
}

#[cfg(test)]
pub(crate) mod tests {
    use ruzstd::encoding::{CompressionLevel, compress_to_vec};

    use super::*;
    use crate::resource::tests::file;

    /// Writes a texture without packed pixels, whose levels have the number of the level as color.
    pub(crate) fn write(side: u16, levels: u8, is_packed: bool) -> Vec<u8> {
        let mut head = vec![0; 20];
        head[4..8].copy_from_slice(&0.25_f32.to_le_bytes());
        for number in [side, side, 1] {
            head.extend(number.to_le_bytes());
        }
        head.extend([4, levels]);
        head.extend([0; 4]);
        let pictures: Vec<Vec<u8>> = (0..levels)
            .map(|level| {
                let side = usize::from(side >> level).max(1);
                let picture = vec![level; side * side * 4];
                let packed = compress_to_vec(picture.as_slice(), CompressionLevel::Fastest);
                match is_packed && packed.len() < picture.len() {
                    true => packed,
                    false => picture,
                }
            })
            .collect();
        let numbers = |numbers: &[u32]| -> Vec<u8> {
            numbers
                .iter()
                .flat_map(|number| number.to_le_bytes())
                .collect()
        };
        // The entry follows its place and count, and its own data follows the entry.
        head.extend(numbers(&[8, 1, PACKED, 8, 12, ZSTD, 8, u32::from(levels)]));
        head.extend(
            pictures
                .iter()
                .flat_map(|picture| (picture.len() as u32).to_le_bytes()),
        );
        let rest: Vec<u8> = pictures.into_iter().rev().flatten().collect();
        file(&[("DATA", &head)], &rest)
    }

    #[test]
    fn has_the_largest_size_first() {
        for is_packed in [false, true] {
            let file = Resource::new(write(8, 3, is_packed)).unwrap();
            let texture = read(&file).unwrap();
            assert_eq!((texture.size, texture.levels), ([8, 8], 3));
            let lengths = [(0, 256), (1, 64), (2, 16)];
            let data = lengths.map(|(level, length)| vec![level; length]).concat();
            assert_eq!(texture.data, data);
            assert_eq!(average(&file).unwrap(), [0.25, 0.0, 0.0]);
        }
    }

    #[test]
    fn leaves_out_sizes_that_need_too_much_memory() {
        let texture = read(&Resource::new(write(4096, 5, true)).unwrap()).unwrap();
        assert_eq!((texture.size, texture.levels), ([1024, 1024], 3));
        assert_eq!(texture.data[0], 2);
    }

    #[test]
    fn packed_pixels_fill_whole_squares() {
        // The sizes have 6 and 3 pixels on each side, so they fill 2 x 2 squares and a single one.
        let mut bytes = write(6, 2, false);
        let picture = bytes.len() - 6 * 6 * 4 - 3 * 3 * 4;
        bytes.truncate(picture);
        let head = 16 + 12;
        bytes[head + 26] = 1;
        let lengths = head + 32 + 8 + 12 + 8 + 4;
        for (at, length) in [(lengths, 32_u32), (lengths + 4, 8)] {
            bytes[at..at + 4].copy_from_slice(&length.to_le_bytes());
        }
        bytes.extend([1; 8]);
        bytes.extend([0; 32]);
        let texture = read(&Resource::new(bytes).unwrap()).unwrap();
        assert_eq!((texture.size, texture.levels), ([8, 8], 2));
        assert_eq!(texture.data, [vec![0; 32], vec![1; 8]].concat());
    }

    #[test]
    fn rejects_a_texture_that_ends_too_early() {
        let bytes = write(8, 2, false);
        let file = Resource::new(bytes[..bytes.len() - 1].to_vec()).unwrap();
        assert!(matches!(read(&file), Err(Error::Short)));
    }
}
