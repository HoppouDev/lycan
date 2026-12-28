//! Reads the painted ground, which is a picture of heights and one of what covers it.

use std::io::Read;
use std::ops::Range;

use flate2::read::DeflateDecoder;
use glam::{Affine3A, Vec2, Vec3};
use meshopt::SimplifyOptions;
use rayon::prelude::*;

use crate::folders::Folders;
use crate::model::Mesh;
use crate::resource::{Error, Reader, Resource, blob};
use crate::texture::Content;

/// Is how many cells a tile has on each side, so that hidden parts of the ground can be left out.
const TILE: usize = 32;
/// Is how far the ground may be off in inches, which are about 5 cm.
const ERROR: f32 = 2.0;
/// Is how many inches a texture covers at the scale 1.
const REPEAT: f32 = 32.0;
/// Is the most samples on a side, so that a broken file can't take all of the memory.
const MOST: u64 = 8192;
/// Is how sharply layers meet in the game, if the map does not say it.
const SHARPNESS: f32 = 0.87;
/// Marks a sample without any ground.
const HOLE: u32 = 1 << 18;

/// Is the painted ground of a map.
#[derive(Clone, Debug, PartialEq)]
pub struct Ground {
    /// Has parts of the ground, whose texture places go from 0 to 1 over all of it.
    pub tiles: Vec<Mesh>,
    /// Is how many samples there are on each side.
    pub side: u32,
    /// Says for each sample what covers it.
    ///
    /// The lowest 5 bits have the number of a layer, the next 5 bits that of another one on top,
    /// and the next 8 bits how much that one covers.
    pub cover: Vec<u32>,
    /// Is what covers it.
    pub layers: Vec<Layer>,
    /// Is how sharply layers meet along their bumps from 0 to 1, or nothing if they only fade.
    pub sharpness: Option<f32>,
}

/// Is what covers parts of the ground, with numbers of textures.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layer<T = usize> {
    /// Has the color, and the roughness instead of how much it covers.
    pub colors: T,
    /// Has x and y of the direction, the height, and how much light arrives in dark corners.
    pub bumps: T,
    /// Is how often both repeat from one side of the ground to the other.
    pub repeats: f32,
    /// Is multiplied with x and z of the direction, so that bumps get steeper below 1.
    pub flatness: f32,
    /// Is multiplied with the height where layers meet.
    pub height: f32,
}

impl<T> Layer<T> {
    /// Returns the same layer with other textures, unless one of them is missing.
    pub(crate) fn with<U>(self, mut find: impl FnMut(T, Content) -> Option<U>) -> Option<Layer<U>> {
        Some(Layer {
            colors: find(self.colors, Content::Colors)?,
            bumps: find(self.bumps, Content::Numbers)?,
            repeats: self.repeats,
            flatness: self.flatness,
            height: self.height,
        })
    }
}

/// Is the ground as it is in its file.
#[derive(Debug)]
pub(crate) struct Heights {
    pub(crate) tiles: Vec<Mesh>,
    pub(crate) side: u32,
    pub(crate) cover: Vec<u32>,
    pub(crate) layers: Vec<Layer<String>>,
    pub(crate) sharpness: Option<f32>,
}

impl Heights {
    /// Reads the ground, whose corner is at a place on the map.
    pub(crate) fn open(folders: &Folders, name: &str, place: Affine3A) -> Result<Self, Error> {
        let path = folders.path(name).ok_or(Error::Missing("ground"))?;
        let file = Resource::open(&path)?;
        let json = file.json()?;
        let number = |name: &'static str| json[name].as_f64().ok_or(Error::Missing(name));
        let side = json["Resolution"]
            .as_u64()
            .filter(|side| (2..=MOST).contains(side));
        let side = side.ok_or(Error::Unknown("ground"))? as usize;
        let size = number("TerrainSize")? as f32;
        let height = number("TerrainHeight")? as f32;

        let mut pictures = Reader::new(blob(&file)?);
        // The version comes first.
        pictures.u32()?;
        let (mut heights, mut cover) = (None, None);
        for _ in 0..pictures.u32()? {
            let name = pictures.text()?;
            let sample = usize::from(pictures.take(1)?[0]);
            let count = pictures.u32()? as usize;
            let length = pictures.u32()? as usize;
            let packed = pictures.take(length)?;
            let picture = match name {
                "heightmap" if sample == 2 => &mut heights,
                "splatmap" if sample == 4 => &mut cover,
                _ => continue,
            };
            if count != side * side {
                return Err(Error::Unknown("ground"));
            }
            *picture = Some(inflate(packed, count * sample)?);
        }
        let heights = heights.ok_or(Error::Missing("heightmap"))?;
        let heights = heights
            .as_chunks()
            .0
            .iter()
            .map(|bytes| u16::from_le_bytes(*bytes));
        let cover = cover.ok_or(Error::Missing("splatmap"))?;
        let grid = Grid {
            side,
            size,
            heights: heights
                .map(|raw| f32::from(raw) / f32::from(u16::MAX) * height)
                .collect(),
            cover: cover
                .as_chunks()
                .0
                .iter()
                .map(|bytes| u32::from_le_bytes(*bytes))
                .collect(),
            place,
        };
        let settings = &json["MaterialSettings"];
        let is_sharp = settings["HeightBlendEnabled"].as_bool().unwrap_or(true);
        let sharpness = settings["HeightBlendSharpness"].as_f64();
        let layers = json["Materials"].as_array().into_iter().flatten();
        let layers = layers
            .map(|layer| read_layer(folders, layer["Path"].as_str().unwrap_or_default(), size));
        Ok(Heights {
            tiles: grid.tiles(),
            side: side as u32,
            cover: grid.cover,
            layers: layers.collect::<Result<_, _>>()?,
            sharpness: is_sharp.then(|| sharpness.map_or(SHARPNESS, |sharpness| sharpness as f32)),
        })
    }
}

/// Reads a layer of ground with this size.
fn read_layer(folders: &Folders, name: &str, size: f32) -> Result<Layer<String>, Error> {
    let path = folders
        .path(name)
        .ok_or(Error::Missing("layer of the ground"))?;
    let json = Resource::open(&path)?.json()?;
    let number = |name: &str| json[name].as_f64().unwrap_or(1.0) as f32;
    let texture = |what| format!("{}_tmat_{what}.generated.vtex", name.trim_suffix(".tmat"));
    Ok(Layer {
        colors: texture("bcr"),
        bumps: texture("nho"),
        repeats: size / REPEAT / number("UVScale").max(f32::EPSILON),
        flatness: 1.0 / number("NormalStrength").max(f32::EPSILON),
        height: number("HeightBlendStrength"),
    })
}

fn inflate(packed: &[u8], size: usize) -> Result<Vec<u8>, Error> {
    let mut picture = Vec::with_capacity(size);
    // Without the limit, a broken file could take all of the memory.
    DeflateDecoder::new(packed)
        .take(size as u64)
        .read_to_end(&mut picture)?;
    (picture.len() == size)
        .then_some(picture)
        .ok_or(Error::Short)
}

/// Has a height for each sample.
struct Grid {
    side: usize,
    size: f32,
    heights: Vec<f32>,
    cover: Vec<u32>,
    place: Affine3A,
}

impl Grid {
    fn tiles(&self) -> Vec<Mesh> {
        let last = self.side - 1;
        let starts: Vec<[usize; 2]> = (0..last)
            .step_by(TILE)
            .flat_map(|y| (0..last).step_by(TILE).map(move |x| [x, y]))
            .collect();
        let tiles = starts.par_iter().map(|start| {
            let [xs, ys] = start.map(|start| start..(start + TILE).min(last) + 1);
            self.tile(&xs, &ys)
        });
        tiles.filter(|tile| !tile.is_empty()).collect()
    }

    fn height(&self, x: usize, y: usize) -> f32 {
        self.heights[x.min(self.side - 1) + y.min(self.side - 1) * self.side]
    }

    /// Returns the ground between these samples.
    fn tile(&self, xs: &Range<usize>, ys: &Range<usize>) -> Mesh {
        let cell = self.size / self.side as f32;
        let mut mesh = Mesh::default();
        for y in ys.clone() {
            for x in xs.clone() {
                // A sample is the middle of a cell.
                let place = (Vec2::new(x as f32, y as f32) + 0.5) * cell;
                let place = self.place.transform_point3(place.extend(self.height(x, y)));
                let slope = |low: f32, high: f32| (low - high) / (2.0 * cell);
                let normal = Vec3::new(
                    slope(self.height(x.saturating_sub(1), y), self.height(x + 1, y)),
                    slope(self.height(x, y.saturating_sub(1)), self.height(x, y + 1)),
                    1.0,
                );
                mesh.positions.push(place);
                mesh.normals
                    .push(self.place.transform_vector3(normal).normalize_or(Vec3::Z));
                mesh.uvs
                    .push((Vec2::new(x as f32, y as f32) + 0.5) / self.side as f32);
            }
        }
        let width = xs.len() as u32;
        let mut indices = Vec::new();
        for y in 0..ys.len() - 1 {
            for x in 0..xs.len() - 1 {
                let corners = [[x, y], [x + 1, y], [x, y + 1], [x + 1, y + 1]];
                let is_hole = |[x, y]: &[usize; 2]| {
                    self.cover[xs.start + x + (ys.start + y) * self.side] & HOLE != 0
                };
                if corners.iter().any(is_hole) {
                    continue;
                }
                let [a, b, c, d] = corners.map(|[x, y]| x as u32 + y as u32 * width);
                indices.extend([a, b, d, a, d, c]);
            }
        }
        let places: Vec<[f32; 3]> = mesh.positions.iter().map(Vec3::to_array).collect();
        // Borders stay as they are, so that no gaps open between tiles.
        let options = SimplifyOptions::LockBorder | SimplifyOptions::ErrorAbsolute;
        mesh.part(meshopt::simplify_decoder(
            &indices, &places, 0, ERROR, options, None,
        ))
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::{env, fs, process};

    use flate2::Compression;
    use flate2::write::DeflateEncoder;
    use serde_json::json;

    use super::*;
    use crate::resource::tests::{file, wrap};

    fn picture(name: &str, sample: u8, count: u32, bytes: &[u8]) -> Vec<u8> {
        let mut packer = DeflateEncoder::new(Vec::new(), Compression::fast());
        packer.write_all(bytes).unwrap();
        let packed = packer.finish().unwrap();
        let mut picture = (name.len() as u32).to_le_bytes().to_vec();
        picture.extend(name.as_bytes());
        picture.push(sample);
        picture.extend(count.to_le_bytes());
        picture.extend((packed.len() as u32).to_le_bytes());
        picture.extend(packed);
        picture
    }

    #[test]
    fn ground_keeps_its_hill_with_fewer_triangles() {
        const SIDE: u32 = 65;
        let folder = env::temp_dir().join(format!("lycan_map-ground-{}", process::id()));
        fs::create_dir_all(&folder).unwrap();
        // The middle sample is the only one that is not on the floor.
        let count = SIDE * SIDE;
        let heights = (0..count).map(|i| if i == count / 2 { u16::MAX } else { 0 });
        let heights: Vec<u8> = heights.flat_map(u16::to_le_bytes).collect();
        let mut pictures = [1_u32, 2].map(u32::to_le_bytes).concat();
        pictures.extend(picture("heightmap", 2, count, &heights));
        pictures.extend(picture(
            "splatmap",
            4,
            count,
            &3_u32.to_le_bytes().repeat(count as usize),
        ));
        let json = json!({
            "Resolution": SIDE, "TerrainSize": 6500.0, "TerrainHeight": 500.0,
            "Materials": [{ "Path": "sand.tmat" }],
            "MaterialSettings": { "HeightBlendSharpness": 0.5 },
        });
        let bytes = file(
            &[
                ("DATA", json.to_string().as_bytes()),
                ("DBLO", &wrap(&pictures)),
            ],
            b"",
        );
        fs::write(folder.join("a.terrain_c"), bytes).unwrap();
        fs::write(
            folder.join("sand.tmat_c"),
            file(&[("DATA", b"{\"UVScale\":2,\"NormalStrength\":4}")], b""),
        )
        .unwrap();
        let place = Affine3A::from_translation(Vec3::new(0.0, 0.0, 10.0));
        let ground = Heights::open(&Folders::only(folder.clone()), "a.terrain", place).unwrap();
        fs::remove_dir_all(folder).unwrap();

        assert_eq!(ground.tiles.len(), 4);
        assert_eq!(
            ground.layers,
            [Layer {
                colors: "sand_tmat_bcr.generated.vtex".to_owned(),
                bumps: "sand_tmat_nho.generated.vtex".to_owned(),
                repeats: 6500.0 / 64.0,
                flatness: 0.25,
                height: 1.0,
            }]
        );
        assert_eq!(ground.sharpness, Some(0.5));
        assert!(ground.cover.iter().all(|cover| *cover == 3));
        let triangles: usize = ground.tiles.iter().map(Mesh::len).sum();
        assert!(triangles < 2 * 64 * 64 / 4, "{triangles} triangles");
        let places = ground.tiles.iter().flat_map(|tile| &tile.positions);
        let top = places.max_by(|a, b| a.z.total_cmp(&b.z)).unwrap();
        assert!(
            top.abs_diff_eq(Vec3::new(3250.0, 3250.0, 510.0), 0.1),
            "{top}"
        );
        for tile in &ground.tiles {
            for corners in tile.indices.as_chunks::<3>().0 {
                let [a, b, c] = corners.map(|corner| tile.positions[corner as usize]);
                assert!((b - a).cross(c - a).z > 0.0);
            }
        }
    }
}
