//! Reads the pixels of textures, which stay packed as the graphics card wants them.

use std::io::{Cursor, Read};
use std::mem::offset_of;

use bytemuck::{CheckedBitPattern, NoUninit, Pod, Zeroable, checked};
use png::{BitDepth, ColorType};
use rayon::prelude::*;
use ruzstd::decoding::StreamingDecoder;

use crate::error::Error;
use crate::folders::Folders;
use crate::resource::{Resource, list_at, read_at};

/// Is how many pixels each side of a packed square has.
const BLOCK: u32 = 4;
/// Is the most pixels on a side of a PNG file, which has no smaller sizes.
const LARGEST_PNG: u32 = 2048;
/// Is the most pixels on a side of a texture that has no smaller sizes, so that a broken file can't take all of the memory.
const LARGEST: u32 = 4096;
/// Is the most pixels on a side of what surrounds everything, because haze and reflections count its sizes.
const LARGEST_CUBE: u32 = 1024;

/// Starts the block that describes a texture.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct Head {
    _version: u16,
    flags: u16,
    /// Is the average color, which is linear.
    average: [f32; 4],
    size: [u16; 2],
    depth: u16,
    format: u8,
    levels: u8,
    _smallest: u32,
    /// Is where the list of extra data starts, counted from this number.
    extras: u32,
    extra_count: u32,
}

impl Head {
    /// Is the flag of a texture that surrounds everything.
    const CUBE: u16 = 0x10;
    /// Is the format of a texture whose pixels are a whole PNG file.
    const PNG: u8 = 16;

    /// Returns what the texture looks like in the file, with all of its sizes.
    fn pixels(&self, content: Content) -> Result<Pixels, Error> {
        let format = match self.format {
            Head::PNG => Format::Rgba8,
            format => checked::try_cast(format).map_err(|_| Error::Unknown("texture"))?,
        };
        let size = self.size.map(u32::from);
        let levels = u32::from(self.levels);
        let most = size[0].max(size[1]);
        let has_all_levels = levels > 0 && most.checked_shr(levels - 1) >= Some(1);
        if self.depth > 1 || !has_all_levels {
            return Err(Error::Unknown("texture"));
        }
        Ok(Pixels {
            content,
            layout: match self.flags & Head::CUBE {
                0 => Layout::Flat,
                _ => Layout::Cube,
            },
            size,
            format,
            levels,
        })
    }
}

/// Describes extra data of a texture.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct Extra {
    kind: u32,
    /// Is where the data starts, counted from this number.
    start: u32,
    length: u32,
}

impl Extra {
    /// Is the kind of extra data that tells how sizes are packed.
    const PACKING: u32 = 4;
}

/// Tells how all sizes of a texture are packed.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct Packing {
    method: u32,
    /// Is where the lengths of all sizes start, counted from this number.
    lengths: u32,
    count: u32,
}

impl Packing {
    /// Says that nothing is packed.
    const NOTHING: u32 = 0;
    /// Says that sizes are packed with Zstandard.
    const ZSTD: u32 = 2;
}

/// Says how pixels are packed, with the number that it has in files.
#[repr(u8)]
#[derive(Clone, Copy, Debug, Eq, PartialEq, CheckedBitPattern, NoUninit)]
pub enum Format {
    /// Has 8 bytes for 16 pixels.
    Bc1 = 1,
    /// Has 16 bytes for 16 pixels.
    Bc3 = 2,
    /// Has 4 bytes for each pixel.
    Rgba8 = 4,
    /// Has 16 bytes for 16 pixels, which can be brighter than white.
    Bc6h = 19,
    /// Has 16 bytes for 16 pixels.
    Bc7 = 20,
    /// Has 8 bytes for 16 pixels, which only have a single number each.
    Bc4 = 27,
}

impl Format {
    /// Returns how many bytes a picture of this size has.
    fn length(self, [width, height]: [u32; 2]) -> usize {
        let blocks = width.div_ceil(BLOCK) as usize * height.div_ceil(BLOCK) as usize;
        match self {
            Format::Bc1 | Format::Bc4 => blocks * 8,
            Format::Bc3 | Format::Bc6h | Format::Bc7 => blocks * 16,
            Format::Rgba8 => width as usize * height as usize * 4,
        }
    }
}

/// Says what the pixels of a texture stand for.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Content {
    /// Are colors, whose values are not linear.
    #[default]
    Colors,
    /// Are numbers, such as directions.
    Numbers,
}

/// Says what shape a texture has.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Layout {
    /// Is a single picture.
    Flat,
    /// Surrounds everything with six squares, to the sides +x, -x, +y, -y, +z and -z.
    Cube,
}

impl Layout {
    /// Returns how many pictures each size has.
    #[must_use]
    pub fn pictures(self) -> u32 {
        match self {
            Layout::Flat => 1,
            Layout::Cube => 6,
        }
    }
}

/// Describes the pixels of a texture.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Pixels {
    /// Says what they stand for.
    pub content: Content,
    /// Says what shape they have.
    pub layout: Layout,
    /// Is how many there are in each direction.
    pub size: [u32; 2],
    /// Says how they are packed.
    pub format: Format,
    /// Is how many sizes there are, each half as large as the one before.
    pub levels: u32,
}

impl Pixels {
    /// Returns how many pixels one of the sizes has in each direction.
    fn size_at(&self, level: u32) -> [u32; 2] {
        self.size
            .map(|side| side.checked_shr(level).unwrap_or(0).max(1))
    }

    /// Returns how many bytes one of the sizes has when it is unpacked.
    fn length_at(&self, level: u32) -> usize {
        self.format.length(self.size_at(level)) * self.layout.pictures() as usize
    }
}

/// Is the ending of pictures that the game keeps as they are.
pub(crate) const PICTURE: &str = ".png";

/// Is a texture.
#[derive(Clone, Debug, PartialEq)]
pub struct Texture {
    pixels: Pixels,
    /// Has all sizes, the largest first.
    data: Vec<u8>,
}

impl Texture {
    /// Creates a texture from the bytes of all sizes, the largest first.
    ///
    /// # Errors
    ///
    /// Fails when there are not as many bytes as the pixels need.
    pub fn new(pixels: Pixels, data: Vec<u8>) -> Result<Self, Error> {
        let length: usize = (0..pixels.levels)
            .map(|level| pixels.length_at(level))
            .sum();
        match pixels.levels > 0 && data.len() == length {
            true => Ok(Texture { pixels, data }),
            false => Err(Error::Unknown("texture")),
        }
    }

    /// Reads a texture without the sizes that have more pixels than this on a side.
    ///
    /// PNG files and what surrounds everything have limits of their own.
    pub(crate) fn read(file: &Resource, content: Content, most: u32) -> Result<Self, Error> {
        let block = file.block("DATA")?;
        let head: Head = read_at(block, 0)?;
        let mut pixels = head.pixels(content)?;
        if head.format == Head::PNG {
            return Texture::new(pixels, unpack_png(file.rest()?, pixels.size, LARGEST_PNG)?);
        }
        let most = match pixels.layout {
            Layout::Flat => most,
            Layout::Cube => LARGEST_CUBE,
        };
        let packed = lengths(block, &head)?;
        let (first, pictures) = pictures(file.rest()?, &pixels, packed.as_deref(), most)?;
        pixels.size = pixels.size_at(first);
        if pixels.format != Format::Rgba8 {
            // The graphics card wants the largest size to fill whole squares.
            pixels.size = pixels.size.map(|side| side.next_multiple_of(BLOCK));
        }
        let mut data = Vec::with_capacity(pictures.iter().map(|picture| picture.length).sum());
        pixels.levels = 0;
        for picture in pictures {
            // This only ends early for sides that are no power of 2.
            if pixels.length_at(pixels.levels) != picture.length {
                break;
            }
            picture.unpack(&mut data)?;
            pixels.levels += 1;
        }
        Texture::new(pixels, data)
    }

    /// Reads a PNG file.
    fn picture(file: &[u8]) -> Result<Self, Error> {
        let reader = png::Decoder::new(Cursor::new(file)).read_info();
        let size = reader.map_err(|_| Error::Unknown("picture"))?.info().size();
        let pixels = Pixels {
            content: Content::Colors,
            layout: Layout::Flat,
            size: size.into(),
            format: Format::Rgba8,
            levels: 1,
        };
        Texture::new(pixels, unpack_png(file, size.into(), LARGEST_PNG)?)
    }

    /// Returns what its pixels are like.
    #[must_use]
    pub fn pixels(&self) -> &Pixels {
        &self.pixels
    }

    /// Returns the bytes of all sizes, the largest first.
    #[must_use]
    pub fn into_data(self) -> Vec<u8> {
        self.data
    }
}

/// Reads textures by their names, and returns the number of each one unless it is broken.
pub(crate) fn read_all(
    folders: &Folders,
    names: &[(String, Content)],
    most: u32,
    problems: &mut Vec<String>,
) -> (Vec<Texture>, Vec<Option<usize>>) {
    let read: Vec<_> = names
        .par_iter()
        .map(|(name, content)| match name.ends_with(PICTURE) {
            true => Texture::picture(&folders.picture(name)?),
            false => Texture::read(&folders.open(name, "texture")?, *content, most),
        })
        .collect();
    let mut textures = Vec::with_capacity(names.len());
    let numbers = names.iter().zip(read).map(|((name, _), texture)| {
        let texture = texture.map_err(|e: Error| problems.push(format!("{name}: {e}")));
        textures.push(texture.ok()?);
        Some(textures.len() - 1)
    });
    let numbers = numbers.collect();
    (textures, numbers)
}

/// Returns the average color of a texture, which is linear.
pub(crate) fn average(file: &Resource) -> Result<[f32; 3], Error> {
    let [red, green, blue, _] = read_at::<Head>(file.block("DATA")?, 0)?.average;
    Ok([red, green, blue])
}

/// Is one size of a texture in its file.
struct Picture<'a> {
    bytes: &'a [u8],
    /// Is how many bytes it has when it is unpacked.
    length: usize,
}

impl Picture<'_> {
    /// Adds the unpacked picture to the end of others.
    fn unpack(&self, data: &mut Vec<u8>) -> Result<(), Error> {
        // A size that would not get smaller is not packed.
        if self.bytes.len() == self.length {
            data.extend_from_slice(self.bytes);
            return Ok(());
        }
        let broken = |_| Error::Unknown("picture");
        let decoder = StreamingDecoder::new(self.bytes).map_err(broken)?;
        let read = decoder.take(self.length as u64).read_to_end(data)?;
        (read == self.length).then_some(()).ok_or(Error::Short)
    }
}

/// Returns the pixels of a PNG file, which has to have this size.
fn unpack_png(file: &[u8], size: [u32; 2], most: u32) -> Result<Vec<u8>, Error> {
    let broken = |_| Error::Unknown("picture");
    let mut reader = png::Decoder::new(Cursor::new(file))
        .read_info()
        .map_err(broken)?;
    let has_bytes = reader.output_color_type() == (ColorType::Rgba, BitDepth::Eight);
    // The size decides how much memory it takes, whatever is in the file.
    if !has_bytes || reader.info().size() != size.into() || size.iter().any(|side| *side > most) {
        return Err(Error::Unknown("picture"));
    }
    let mut data = vec![0; Format::Rgba8.length(size)];
    reader.next_frame(&mut data).map_err(broken)?;
    Ok(data)
}

/// Returns the first size that is small enough, and the pictures from it on.
fn pictures<'a>(
    mut rest: &'a [u8],
    pixels: &Pixels,
    packed: Option<&[u32]>,
    most: u32,
) -> Result<(u32, Vec<Picture<'a>>), Error> {
    let is_small = |level: &u32| pixels.size_at(*level).iter().all(|side| *side <= most);
    let first = (0..pixels.levels).find(is_small);
    let first = first.unwrap_or(pixels.levels - 1);
    if pixels.size_at(first).iter().any(|side| *side > LARGEST) {
        return Err(Error::Unknown("texture"));
    }
    let mut pictures = Vec::new();
    // The smallest size comes first in the file.
    for level in (first..pixels.levels).rev() {
        let length = pixels.length_at(level);
        let packed = packed.map_or(length, |packed| packed[level as usize] as usize);
        let (bytes, larger) = rest.split_at_checked(packed).ok_or(Error::Short)?;
        rest = larger;
        pictures.push(Picture { bytes, length });
    }
    pictures.reverse();
    Ok((first, pictures))
}

/// Returns how many bytes each size has in the file, or nothing when none is packed.
fn lengths(block: &[u8], head: &Head) -> Result<Option<Vec<u32>>, Error> {
    let list = offset_of!(Head, extras) + head.extras as usize;
    let extras: Vec<Extra> = list_at(block, list, head.extra_count as usize)?;
    let is_packing = |extra: &Extra| extra.kind == Extra::PACKING;
    let Some(i) = extras.iter().position(is_packing) else {
        return Ok(None);
    };
    let at = list + i * size_of::<Extra>() + offset_of!(Extra, start) + extras[i].start as usize;
    let packing: Packing = read_at(block, at)?;
    match packing.method {
        Packing::NOTHING => return Ok(None),
        Packing::ZSTD => {}
        _ => return Err(Error::Unknown("texture")),
    }
    if packing.count < u32::from(head.levels) {
        return Err(Error::Short);
    }
    let lengths = at + offset_of!(Packing, lengths) + packing.lengths as usize;
    list_at(block, lengths, usize::from(head.levels)).map(Some)
}

#[cfg(test)]
pub(crate) mod tests {
    use bytemuck::{bytes_of, cast_slice};
    use ruzstd::encoding::{CompressionLevel, compress_to_vec};

    use super::*;
    use crate::resource::tests::{Packing as Form, file};

    /// Writes a texture with these pictures, the largest first.
    fn compile(head: Head, pictures: &[Vec<u8>]) -> Vec<u8> {
        let lengths: Vec<u32> = pictures
            .iter()
            .map(|picture| picture.len() as u32)
            .collect();
        // Everything follows right after what tells where it is.
        let head = Head {
            levels: pictures.len() as u8,
            extras: (size_of::<Head>() - offset_of!(Head, extras)) as u32,
            extra_count: 1,
            ..head
        };
        let extra = Extra {
            kind: Extra::PACKING,
            start: (size_of::<Extra>() - offset_of!(Extra, start)) as u32,
            length: size_of::<Packing>() as u32,
        };
        let packing = Packing {
            method: Packing::ZSTD,
            lengths: (size_of::<Packing>() - offset_of!(Packing, lengths)) as u32,
            count: lengths.len() as u32,
        };
        let block = [
            bytes_of(&head),
            bytes_of(&extra),
            bytes_of(&packing),
            cast_slice(&lengths),
        ];
        let rest: Vec<u8> = pictures.iter().rev().flatten().copied().collect();
        file(&[("DATA", &block.concat())], &rest)
    }

    /// Returns the head of a square texture.
    fn head(side: u16, format: Format) -> Head {
        Head {
            average: [0.25, 0.0, 0.0, 0.0],
            size: [side; 2],
            depth: 1,
            format: format as u8,
            ..Head::zeroed()
        }
    }

    /// Writes a texture whose sizes have the number of their level as color.
    pub(crate) fn write(side: u16, levels: u8, form: Form) -> Vec<u8> {
        let pictures = (0..levels).map(|level| {
            let side = usize::from(side >> level).max(1);
            let picture = vec![level; side * side * 4];
            let packed = compress_to_vec(picture.as_slice(), CompressionLevel::Fastest);
            match form == Form::Packed && packed.len() < picture.len() {
                true => packed,
                false => picture,
            }
        });
        compile(head(side, Format::Rgba8), &pictures.collect::<Vec<_>>())
    }

    fn read(bytes: Vec<u8>) -> Result<Texture, Error> {
        Texture::read(&Resource::new(bytes)?, Content::Colors, 1024)
    }

    #[test]
    fn has_the_largest_size_first() {
        for form in [Form::Plain, Form::Packed] {
            let bytes = write(8, 3, form);
            let color = average(&Resource::new(bytes.clone()).unwrap()).unwrap();
            assert_eq!(color, [0.25, 0.0, 0.0]);
            let texture = read(bytes).unwrap();
            assert_eq!((texture.pixels.size, texture.pixels.levels), ([8, 8], 3));
            let lengths = [(0, 256), (1, 64), (2, 16)];
            let data = lengths.map(|(level, length)| vec![level; length]).concat();
            assert_eq!(texture.data, data);
        }
    }

    #[test]
    fn a_texture_around_everything_has_six_squares() {
        let head = Head {
            flags: Head::CUBE,
            ..head(2, Format::Rgba8)
        };
        let texture = read(compile(head, &[vec![7; 96]])).unwrap();
        assert_eq!(texture.pixels.layout, Layout::Cube);
        assert_eq!(texture.data.len(), 96);
    }

    #[test]
    fn leaves_out_sizes_that_need_too_much_memory() {
        let texture = read(write(4096, 5, Form::Packed)).unwrap();
        let pixels = texture.pixels;
        assert_eq!((pixels.size, pixels.levels), ([1024, 1024], 3));
        assert_eq!(texture.data[0], 2);
    }

    #[test]
    fn rejects_a_large_texture_without_smaller_sizes() {
        for (side, is_fine) in [(4096, true), (4100, false)] {
            let pixels = vec![0; Format::Bc1.length([side; 2])];
            let side = side as u16;
            let found = read(compile(head(side, Format::Bc1), &[pixels]));
            assert_eq!(found.is_ok(), is_fine, "{side}");
        }
    }

    /// Writes a texture that says it has this size, and has a PNG file with 2 x 1 pixels.
    fn write_png(size: [u16; 2], color: ColorType) -> Vec<u8> {
        let mut png = Vec::new();
        let mut encoder = png::Encoder::new(&mut png, 2, 1);
        encoder.set_color(color);
        let pixels = [1, 2, 3, 4, 5, 6, 7, 8];
        let mut writer = encoder.write_header().unwrap();
        let pixels = &pixels[..2 * color.samples()];
        writer.write_image_data(pixels).unwrap();
        writer.finish().unwrap();
        let head = Head {
            size,
            format: Head::PNG,
            levels: 1,
            ..head(0, Format::Rgba8)
        };
        file(&[("DATA", bytes_of(&head))], &png)
    }

    #[test]
    fn unpacks_pictures_that_are_files_themselves() {
        let texture = read(write_png([2, 1], ColorType::Rgba)).unwrap();
        assert_eq!(texture.pixels.format, Format::Rgba8);
        assert_eq!(texture.data, [1, 2, 3, 4, 5, 6, 7, 8]);
        let others = [
            write_png([2, 2], ColorType::Rgba),
            write_png([2, 1], ColorType::Rgb),
        ];
        for other in others {
            assert!(matches!(read(other), Err(Error::Unknown("picture"))));
        }
    }

    #[test]
    fn leaves_out_pictures_that_need_too_much_memory() {
        let file = Resource::new(write_png([2, 1], ColorType::Rgba)).unwrap();
        let png = file.rest().unwrap();
        assert!(unpack_png(png, [2, 1], 2).is_ok());
        assert!(unpack_png(png, [2, 1], 1).is_err());
    }

    #[test]
    fn a_low_limit_leaves_out_nothing_that_has_no_smaller_size() {
        let around = Head {
            flags: Head::CUBE,
            ..head(2, Format::Rgba8)
        };
        let around = compile(around, &[vec![7; 96], vec![8; 24]]);
        for bytes in [write_png([2, 1], ColorType::Rgba), around] {
            let file = Resource::new(bytes).unwrap();
            let texture = Texture::read(&file, Content::Colors, 1).unwrap();
            assert_eq!(texture.pixels.size[0], 2);
        }
    }

    #[test]
    fn packed_pixels_fill_whole_squares() {
        // The sizes have 6 and 3 pixels on each side, so they fill 2 x 2 squares and a single one.
        let pictures = [vec![0; 32], vec![1; 8]];
        let texture = read(compile(head(6, Format::Bc1), &pictures)).unwrap();
        assert_eq!((texture.pixels.size, texture.pixels.levels), ([8, 8], 2));
        assert_eq!(texture.data, pictures.concat());
    }

    #[test]
    fn rejects_a_texture_that_ends_too_early() {
        let mut bytes = write(8, 2, Form::Plain);
        bytes.pop();
        assert!(matches!(read(bytes), Err(Error::Short)));
    }

    #[test]
    fn rejects_pixels_that_need_more_bytes() {
        let pixels = Pixels {
            content: Content::Colors,
            layout: Layout::Flat,
            size: [2, 2],
            format: Format::Rgba8,
            levels: 2,
        };
        assert!(Texture::new(pixels, vec![0; 20]).is_ok());
        assert!(Texture::new(pixels, vec![0; 16]).is_err());
    }
}
