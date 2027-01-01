//! Reads morphs, which change the form of a mesh without bones, such as for the face of a cat.
//!
//! A picture has how far each corner moves, in rectangles for each morph that leave out corners without a change.

use glam::Vec3;
use heatel::kv3::Value;

use crate::error::Error;
use crate::folders::Folders;
use crate::kv3::{self, float, list, number, numbers};
use crate::mesh::Corners;
use crate::resource::Resource;
use crate::texture::{Content, Format, Texture};

/// Is more corners than any mesh with morphs has, so that a broken file can't take all of the memory.
const MOST_CORNERS: usize = 1 << 20;
/// Is more changes than all morphs of any model have together, for the same reason.
const MOST_CHANGES: usize = 1 << 22;
/// Is the largest side of a picture with changes.
const LARGEST: u32 = 4096;
/// Is how many bytes a pixel has.
const PIXEL: usize = 4;

/// Has everything that can change the form of a mesh.
#[derive(Debug, Default)]
pub(crate) struct Morphs {
    pub(crate) names: Vec<String>,
    /// Are the changes of place and direction by each morph, for each corner.
    changes: Vec<Vec<[Vec3; 2]>>,
}

/// Is the picture that has all changes.
struct Atlas {
    size: [usize; 2],
    pixels: Vec<u8>,
}

impl Morphs {
    /// Reads the morphs of a model, which most have none of.
    pub(crate) fn read(folders: &Folders, file: &Resource) -> Result<Self, Error> {
        let Some(block) = file.blocks("MRPH").next() else {
            return Ok(Morphs::default());
        };
        // Shortcut: all corners have to be in one mesh, read which mesh has which morphs once a model needs it.
        if file.blocks("MBUF").count() != 1 {
            return Err(Error::Unknown("morph"));
        }
        let data = kv3::read(block)?;
        let picture = kv3::path(&data, "m_pTextureAtlas").ok_or(Error::Missing("morph"))?;
        let picture = folders.open(picture, "texture")?;
        let picture = Texture::read(&picture, Content::Numbers, LARGEST)?;
        Morphs::unpack(&data, picture)
    }

    /// Returns all morphs from what a file says about them and their picture.
    fn unpack(data: &Value, picture: Texture) -> Result<Self, Error> {
        let pixels = picture.pixels();
        if pixels.format != Format::Rgba8 {
            return Err(Error::Unknown("morph"));
        }
        let atlas = Atlas {
            size: pixels.size.map(|side| side as usize),
            pixels: picture.into_data(),
        };
        let size = ["m_nWidth", "m_nHeight"].map(|side| number(data, side).unwrap_or(0));
        let count = size[0].checked_mul(size[1]);
        let count = count.filter(|count| (1..=MOST_CORNERS).contains(count));
        let count = count.ok_or(Error::Unknown("morph"))?;
        let morphs = list(data, "m_morphDatas");
        check(morphs.len(), count)?;
        let mut all = Morphs::default();
        for morph in morphs {
            let mut changes = vec![[Vec3::ZERO; 2]; count];
            for part in list(morph, "m_morphRectDatas") {
                atlas.change(part, size[0], &mut changes)?;
            }
            let name = morph.get("m_name").and_then(Value::as_str);
            all.names.push(name.unwrap_or_default().to_owned());
            all.changes.push(changes);
        }
        Ok(all)
    }

    /// Gives the corners of a whole mesh their changes.
    pub(crate) fn add_to(&self, corners: &mut Corners) -> Result<(), Error> {
        let count = corners.positions.len();
        check(self.changes.len(), count)?;
        let changes = self.changes.iter().map(|changes| {
            let mut changes = changes.clone();
            changes.resize(count, [Vec3::ZERO; 2]);
            changes
        });
        corners.morphs = changes.collect();
        Ok(())
    }
}

/// Checks that there is enough memory for the changes of so many corners by each morph.
fn check(morphs: usize, corners: usize) -> Result<(), Error> {
    match morphs.saturating_mul(corners) <= MOST_CHANGES {
        true => Ok(()),
        false => Err(Error::Unknown("morph")),
    }
}

impl Atlas {
    /// Puts a rectangle of the picture into the changes of a morph, whose corners lie in rows of this width.
    fn change(&self, part: &Value, width: usize, changes: &mut [[Vec3; 2]]) -> Result<(), Error> {
        let pixel = |from: &Value, name, axis: usize| {
            let share = float(from, name).filter(|share| (0.0..=1.0).contains(share))?;
            Some((share * self.size[axis] as f32).round() as usize)
        };
        let size = (pixel(part, "m_flUWidthSrc", 0)).zip(pixel(part, "m_flVHeightSrc", 1));
        let (wide, high) = size.ok_or(Error::Missing("morph"))?;
        let at = (number(part, "m_nXLeftDst")).zip(number(part, "m_nYTopDst"));
        let (left, top) = at.ok_or(Error::Missing("morph"))?;
        // The first one has places and the second one directions.
        for (kind, bundle) in list(part, "m_bundleDatas").iter().take(2).enumerate() {
            let scale = |name| {
                let [x, y, z, _] = numbers(bundle.get(name)?)?;
                Some(Vec3::new(x, y, z))
            };
            let scale = scale("m_offsets").zip(scale("m_ranges"));
            let (low, range) = scale.ok_or(Error::Missing("morph"))?;
            let from = (pixel(bundle, "m_flULeftSrc", 0)).zip(pixel(bundle, "m_flVTopSrc", 1));
            let (x, y) = from.ok_or(Error::Missing("morph"))?;
            for (row, column) in (0..high).flat_map(|row| (0..wide).map(move |x| (row, x))) {
                let start = ((y + row) * self.size[0] + x + column) * PIXEL;
                let pixel = self.pixels.get(start..start + PIXEL).ok_or(Error::Short)?;
                let share = [pixel[0], pixel[1], pixel[2]].map(|part| f32::from(part) / 255.0);
                let corner = top.checked_add(row).and_then(|row| row.checked_mul(width));
                let corner = corner.and_then(|first| first.checked_add(left + column));
                let change = corner.and_then(|corner| changes.get_mut(corner));
                change.ok_or(Error::Short)?[kind] = low + range * Vec3::from(share);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value as Json, json};

    use super::*;
    use crate::kv3::tests::write;
    use crate::resource::tests::{Packing, file};
    use crate::texture::{Layout, Pixels};

    /// Returns the morphs of six corners in rows of three, with a change for the two at the bottom right.
    fn read(left: usize) -> Result<Morphs, Error> {
        let bundle = |left: f32, low: f32| -> Json {
            json!({
                "m_flULeftSrc": left, "m_flVTopSrc": 0.5,
                "m_offsets": [low, 0.0, 0.0, 0.0], "m_ranges": [0.0, 0.0, 2.0, 0.0],
            })
        };
        let data = json!({ "m_nWidth": 3, "m_nHeight": 2, "m_morphDatas": [{
            "m_name": "smile", "m_morphRectDatas": [{
                "m_nXLeftDst": left, "m_nYTopDst": 1, "m_flUWidthSrc": 0.5, "m_flVHeightSrc": 0.5,
                "m_bundleDatas": [bundle(0.0, -1.0), bundle(0.5, 3.0)],
            }],
        }] });
        let bytes = file(&[("DATA", &write(&data, Packing::Plain))], b"");
        let data = kv3::read(Resource::new(bytes)?.block("DATA")?)?;
        let pixels = Pixels {
            content: Content::Numbers,
            layout: Layout::Flat,
            size: [4, 2],
            format: Format::Rgba8,
            levels: 1,
        };
        // Only the blue of the lower row is used.
        let blues = [9, 9, 9, 9, 0, 255, 51, 0];
        let picture = blues.iter().flat_map(|blue| [0, 0, *blue, 0]);
        Morphs::unpack(&data, Texture::new(pixels, picture.collect())?)
    }

    #[test]
    fn a_morph_moves_the_right_corners() {
        let morphs = read(1).unwrap();
        assert_eq!(morphs.names, ["smile"]);
        let mut corners = Corners {
            positions: vec![Vec3::ZERO; 7],
            ..Corners::default()
        };
        morphs.add_to(&mut corners).unwrap();
        let mut expected = [[Vec3::ZERO; 2]; 7];
        expected[4] = [Vec3::new(-1.0, 0.0, 0.0), Vec3::new(3.0, 0.0, 0.4)];
        expected[5] = [Vec3::new(-1.0, 0.0, 2.0), Vec3::new(3.0, 0.0, 0.0)];
        assert_eq!(corners.morphs, [expected]);
        // Parts of a mesh count their corners anew.
        corners.normals = vec![Vec3::Z; 7];
        corners.uvs = vec![glam::Vec2::ZERO; 7];
        let part = corners.part([5, 4, 0]);
        assert_eq!(
            part.corners().morphs,
            [[expected[5], expected[4], expected[0]]]
        );
    }

    #[test]
    fn rejects_morphs_of_corners_that_are_missing() {
        assert!(matches!(read(2), Err(Error::Short)));
    }
    #[test]
    fn rejects_more_morphs_than_fit_into_the_memory() {
        let morphs = vec![json!({}); 5];
        let data = json!({ "m_nWidth": 1024, "m_nHeight": 1024, "m_morphDatas": morphs });
        let bytes = file(&[("DATA", &write(&data, Packing::Plain))], b"");
        let data = Resource::new(bytes).unwrap();
        let data = kv3::read(data.block("DATA").unwrap()).unwrap();
        let pixels = Pixels {
            content: Content::Numbers,
            layout: Layout::Flat,
            size: [1; 2],
            format: Format::Rgba8,
            levels: 1,
        };
        let picture = Texture::new(pixels, vec![0; 4]).unwrap();
        let found = Morphs::unpack(&data, picture);
        assert!(matches!(found, Err(Error::Unknown("morph"))));

        // A mesh can have far more corners than the morphs say.
        let mut corners = Corners {
            positions: vec![Vec3::ZERO; MOST_CHANGES + 1],
            ..Corners::default()
        };
        assert!(read(1).unwrap().add_to(&mut corners).is_err());
    }
}
