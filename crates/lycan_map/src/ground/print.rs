//! Reads what feet leave on soft ground.

use crate::error::Error;
use crate::folders::Folders;
use crate::json::{number, numbers, texture};
use crate::texture::Content;

/// Is how deep a hollow of the strength 1 looks, compared with its size (`Decal.cs`).
const DEEP: f32 = 0.25;

/// Is a hollow that a foot leaves, with numbers of textures.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Print<T = usize> {
    /// Has the color, and how much of the ground it covers.
    pub colors: T,
    /// Has the direction.
    pub bumps: T,
    /// Is 1 at the level of the ground, and less below it.
    pub heights: T,
    /// Has the roughness, how much it is like metal, and how much light arrives in dark corners.
    pub shades: Option<T>,
    /// Is multiplied with the same three numbers, or has them if there is no texture.
    pub shade: [f32; 3],
    /// Is its width and its length in inches.
    pub size: [f32; 2],
    /// Is how deep it looks, compared with its size.
    pub depth: f32,
    /// Is how much of its color mixes with that of the ground.
    pub strength: f32,
}

impl<T> Print<T> {
    /// Returns the same print with other textures, unless one of them is missing.
    pub(super) fn with<U>(
        &self,
        find: &mut impl FnMut(&T, Content) -> Option<U>,
    ) -> Option<Print<U>> {
        let shades = self.shades.as_ref();
        Some(Print {
            colors: find(&self.colors, Content::Colors)?,
            bumps: find(&self.bumps, Content::Numbers)?,
            heights: find(&self.heights, Content::Numbers)?,
            shades: match shades {
                Some(shades) => Some(find(shades, Content::Numbers)?),
                None => None,
            },
            shade: self.shade,
            size: self.size,
            depth: self.depth,
            strength: self.strength,
        })
    }
}

impl Print<String> {
    /// Are the files for a bare foot and for a shoe.
    pub(crate) const FILES: [&str; 2] = [
        "textures/fx/decal/paw_print.decal",
        "textures/fx/decal/shoe_print.decal",
    ];

    /// Reads the print in this file.
    pub(crate) fn open(folders: &Folders, name: &str) -> Result<Self, Error> {
        let json = folders.open(name, "print")?.json()?;
        let picture = |name: &'static str| {
            let picture = texture(&json[name]).ok_or(Error::Missing(name))?;
            Ok::<_, Error>(picture.to_owned())
        };
        // The game makes a picture of a single color itself, so there is no file for it.
        let plain = &json["RoughMetalOcclusionTexture"];
        let shades = texture(plain).map(str::to_owned);
        let shade = match shades {
            Some(_) => [1.0; 3],
            None => {
                let color = numbers(&plain["data"]["Color"]);
                let [rough, metal, shade, _] = color.ok_or(Error::Missing("shade of a print"))?;
                [rough, metal, shade]
            }
        };
        Ok(Print {
            colors: picture("ColorTexture")?,
            bumps: picture("NormalTexture")?,
            heights: picture("HeightTexture")?,
            shades,
            shade,
            size: [number(&json, "Width")?, number(&json, "Height")?],
            depth: number(&json, "ParallaxStrength")? * DEEP,
            strength: number(&json, "ColorMix")?,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::{env, fs, process};

    use serde_json::json;

    use super::*;
    use crate::resource::tests::file;

    #[test]
    fn a_print_has_a_texture_or_a_color_for_its_shade() {
        let folder = env::temp_dir().join(format!("lycan_map-print-{}", process::id()));
        fs::create_dir_all(&folder).unwrap();
        let read = |shade| {
            let json = json!({
                "ColorTexture": { "compiled": "color.vtex" },
                "NormalTexture": { "compiled": "normal.vtex" },
                "HeightTexture": { "compiled": "height.vtex" },
                "RoughMetalOcclusionTexture": shade,
                "Width": 8.5, "Height": 10.3, "ParallaxStrength": 0.5, "ColorMix": 0.1,
            });
            let bytes = file(&[("DATA", json.to_string().as_bytes())], b"");
            fs::write(folder.join("a.decal_c"), bytes).unwrap();
            Print::open(&Folders::only(folder.clone()), "a.decal")
        };
        let painted = read(json!({ "compiled": "shade.vtex" })).unwrap();
        let plain = read(json!({ "data": { "Color": "0,0.5,1,1" }, "compiled": null })).unwrap();
        let broken = read(json!(null));
        fs::remove_dir_all(&folder).unwrap();

        assert_eq!(painted.shades.as_deref(), Some("shade.vtex"));
        assert_eq!((painted.shade, painted.depth), ([1.0; 3], 0.125));
        assert_eq!((plain.shades, plain.shade), (None, [0.0, 0.5, 1.0]));
        assert_eq!((plain.size, plain.strength), ([8.5, 10.3], 0.1));
        assert!(broken.is_err());
        let mut find = |name: &String, _| (name != "height.vtex").then_some(0);
        assert_eq!(painted.with(&mut find), None);
    }
}
