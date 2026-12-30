//! Reads the painted ground, which is a picture of heights and one of what covers it.

mod grid;
mod pictures;
mod print;
mod soil;

use glam::Affine3A;
use serde_json::Value;

use self::grid::Grid;
use self::pictures::Pictures;
pub use self::print::Print;
pub use self::soil::Soil;
use crate::error::Error;
use crate::folders::Folders;
use crate::json::{list, path};
use crate::mesh::Mesh;
use crate::resource::Resource;
use crate::texture::Content;

/// Is how many inches a texture covers at the scale 1.
const REPEAT: f32 = 32.0;
/// Is the most samples on a side, so that a broken file can't take all of the memory.
const MOST: u32 = 8192;
/// Is how sharply layers meet in the game, if the map does not say it.
const SHARPNESS: f32 = 0.87;
/// Are the surfaces on which feet leave prints.
const SOFT: [&str; 2] = ["terrain_sand.surface", "terrain_mud.surface"];

/// Is the painted ground of a map, with numbers of textures.
#[derive(Clone, Debug, PartialEq)]
pub struct Ground<T = usize> {
    tiles: Vec<Mesh>,
    side: u32,
    /// Has a number for each sample, so its length is the square of the side.
    cover: Vec<u32>,
    layers: Vec<Layer<T>>,
    sharpness: Option<f32>,
    soil: Soil,
    prints: [Option<Print<T>>; 2],
}

impl<T> Ground<T> {
    /// Returns parts of the ground, whose texture places go from 0 to 1 over all of it.
    #[must_use]
    pub fn tiles(&self) -> &[Mesh] {
        &self.tiles
    }

    /// Returns only the parts of the ground, and where feet leave prints.
    #[must_use]
    pub fn into_parts(self) -> (Vec<Mesh>, Soil) {
        (self.tiles, self.soil)
    }

    /// Returns how many samples there are on each side.
    #[must_use]
    pub fn side(&self) -> u32 {
        self.side
    }

    /// Returns for each sample what covers it.
    ///
    /// The lowest 5 bits have the number of a layer, the next 5 bits that of another one on top,
    /// and the next 8 bits how much that one covers.
    #[must_use]
    pub fn cover(&self) -> &[u32] {
        &self.cover
    }

    /// Returns what covers it.
    #[must_use]
    pub fn layers(&self) -> &[Layer<T>] {
        &self.layers
    }

    /// Returns how sharply layers meet along their bumps from 0 to 1, if they do not only fade.
    #[must_use]
    pub fn sharpness(&self) -> Option<f32> {
        self.sharpness
    }

    /// Returns what bare feet and shoes leave on soft ground, unless it can't be shown.
    #[must_use]
    pub fn prints(&self) -> &[Option<Print<T>>; 2] {
        &self.prints
    }

    /// Replaces all textures, or returns nothing if one of a layer has no replacement.
    pub(crate) fn with<U>(
        self,
        find: &mut impl FnMut(&T, Content) -> Option<U>,
    ) -> Option<Ground<U>> {
        let layers = self.layers.iter().map(|layer| layer.with(find));
        Some(Ground {
            layers: layers.collect::<Option<_>>()?,
            tiles: self.tiles,
            side: self.side,
            cover: self.cover,
            sharpness: self.sharpness,
            soil: self.soil,
            prints: self.prints.map(|print| print?.with(find)),
        })
    }
}

impl Ground<String> {
    /// Reads the ground, whose corner is at a place on the map.
    pub(crate) fn open(folders: &Folders, name: &str, place: Affine3A) -> Result<Self, Error> {
        let file = folders.open(name, "ground")?;
        let json = file.json()?;
        let number = |name: &'static str| {
            let number = json[name].as_f64().ok_or(Error::Missing(name))?;
            Ok::<_, Error>(number as f32)
        };
        let side = json["Resolution"].as_u64();
        let side = side.and_then(|side| u32::try_from(side).ok());
        let side = side.filter(|side| (2..=MOST).contains(side));
        let side = side.ok_or(Error::Unknown("ground"))?;
        let size = number("TerrainSize")?;
        let height = number("TerrainHeight")?;

        let samples = side as usize * side as usize;
        let Pictures { heights, cover } = Pictures::read(file.blob()?, samples)?;
        let heights = heights.into_iter();
        let grid = Grid {
            side: side as usize,
            size,
            heights: heights
                .map(|raw| f32::from(raw) / f32::from(u16::MAX) * height)
                .collect(),
            cover: &cover,
            place,
        };
        let tiles = grid.tiles();
        let heights = grid.heights;
        let layers = list(&json["Materials"]).iter();
        let layers = layers
            .map(|layer| Layer::open(folders, layer["Path"].as_str().unwrap_or_default(), size));
        let layers = layers.collect::<Result<Vec<_>, _>>()?;
        let is_soft = cover.iter().map(|cover| {
            let is_covered = (cover >> 10) & 255 >= 128;
            let layer = if is_covered { cover >> 5 } else { *cover } & 31;
            layers
                .get(layer as usize)
                .is_some_and(|layer| layer.is_soft)
        });
        let soil = Soil {
            side: side as usize,
            size,
            heights,
            is_soft: is_soft.collect(),
            place,
        };
        Ok(Ground {
            prints: [None, None],
            soil,
            layers,
            tiles,
            side,
            cover,
            sharpness: sharpness(&json["MaterialSettings"]),
        })
    }

    /// Reads what feet leave on it, if any part of it is soft.
    pub(crate) fn read_prints(&mut self, folders: &Folders, problems: &mut Vec<String>) {
        if self.layers.iter().any(|layer| layer.is_soft) {
            self.prints = Print::FILES.map(|name| {
                let print = Print::open(folders, name);
                print
                    .map_err(|e| problems.push(format!("{name}: {e}")))
                    .ok()
            });
        }
    }
}

/// Returns how sharply layers meet, if they do not only fade.
fn sharpness(settings: &Value) -> Option<f32> {
    let is_sharp = settings["HeightBlendEnabled"].as_bool().unwrap_or(true);
    let sharpness = settings["HeightBlendSharpness"].as_f64();
    is_sharp.then(|| sharpness.map_or(SHARPNESS, |sharpness| sharpness as f32))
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
    /// Says whether feet leave prints on it.
    pub is_soft: bool,
}

impl<T> Layer<T> {
    /// Returns the same layer with other textures, unless one of them is missing.
    fn with<U>(&self, find: &mut impl FnMut(&T, Content) -> Option<U>) -> Option<Layer<U>> {
        Some(Layer {
            colors: find(&self.colors, Content::Colors)?,
            bumps: find(&self.bumps, Content::Numbers)?,
            repeats: self.repeats,
            flatness: self.flatness,
            height: self.height,
            is_soft: self.is_soft,
        })
    }
}

impl Layer<String> {
    /// Reads a layer of ground with this size.
    fn open(folders: &Folders, name: &str, size: f32) -> Result<Self, Error> {
        let file = folders
            .path(name)
            .ok_or(Error::Missing("layer of the ground"))?;
        let json = Resource::open(&file)?.json()?;
        let number = |name: &str| json[name].as_f64().unwrap_or(1.0) as f32;
        let surface = path(&json["Surface"]).unwrap_or_default();
        let texture = |what| format!("{}_tmat_{what}.generated.vtex", name.trim_suffix(".tmat"));
        Ok(Layer {
            colors: texture("bcr"),
            bumps: texture("nho"),
            repeats: size / REPEAT / number("UVScale").max(f32::EPSILON),
            flatness: 1.0 / number("NormalStrength").max(f32::EPSILON),
            height: number("HeightBlendStrength"),
            is_soft: SOFT.iter().any(|soft| surface.ends_with(soft)),
        })
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::{env, fs, process};

    use flate2::Compression;
    use flate2::write::DeflateEncoder;
    use glam::Vec3;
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
            &0_u32.to_le_bytes().repeat(count as usize),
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
            file(
                &[(
                    "DATA",
                    b"{\"UVScale\":2,\"NormalStrength\":4,\"Surface\":\"a/terrain_mud.surface\"}",
                )],
                b"",
            ),
        )
        .unwrap();
        let place = Affine3A::from_translation(Vec3::new(0.0, 0.0, 10.0));
        let folders = Folders::only(folder.clone());
        let mut ground = Ground::open(&folders, "a.terrain", place).unwrap();
        let mut problems = Vec::new();
        ground.read_prints(&folders, &mut problems);
        fs::remove_dir_all(folder).unwrap();

        // Without the files for prints, everything else is still there.
        assert_eq!((ground.prints(), problems.len()), (&[None, None], 2));
        assert_eq!(ground.tiles.len(), 4);
        assert_eq!(
            ground.layers,
            [Layer {
                colors: "sand_tmat_bcr.generated.vtex".to_owned(),
                bumps: "sand_tmat_nho.generated.vtex".to_owned(),
                repeats: 6500.0 / 64.0,
                flatness: 0.25,
                height: 1.0,
                is_soft: true,
            }]
        );
        assert_eq!(ground.sharpness, Some(0.5));
        assert!(ground.cover.iter().all(|cover| *cover == 0));
        let [print, _] = ground.soil.print(Vec3::new(3250.0, 3250.0, 0.0)).unwrap();
        assert!((print.z - 510.0).abs() < 0.1, "{print}");
        let triangles: usize = ground.tiles.iter().map(Mesh::len).sum();
        assert!(triangles < 2 * 64 * 64 / 4, "{triangles} triangles");
        let places = ground
            .tiles
            .iter()
            .flat_map(|tile| &tile.corners().positions);
        let top = places.max_by(|a, b| a.z.total_cmp(&b.z)).unwrap();
        assert!(
            top.abs_diff_eq(Vec3::new(3250.0, 3250.0, 510.0), 0.1),
            "{top}"
        );
        for tile in &ground.tiles {
            for triangle in tile.triangles() {
                let [a, b, c] = tile.places(triangle);
                assert!((b - a).cross(c - a).z > 0.0);
            }
        }
    }
}
