//! Finds the pictures of small effects around characters, such as sparkles.

use super::prefab::Prefab;
use crate::error::Error;
use crate::folders::Folders;
use crate::json::{sprite, texture};
use crate::names::Names;
use crate::texture::Content;

/// Is the component that shows a picture on particles.
const SHOWN: &str = "Sandbox.ParticleSpriteRenderer";

/// Is the picture of a small effect.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Sprite {
    /// Shows a sparkle on a shiny fish.
    Sparkle,
    /// Is a ring on the water.
    Ripple,
    /// Has the pictures of a splash one after another.
    Splash,
    /// Is a bubble below the water.
    Bubble,
    /// Is a drop of water.
    Drop,
    /// Is what a bare foot leaves on the ground.
    Paw,
    /// Is what a shoe leaves on the ground.
    Shoe,
}

impl Sprite {
    /// Are all pictures, in the order of their numbers.
    pub const ALL: [Sprite; 7] = [
        Sprite::Sparkle,
        Sprite::Ripple,
        Sprite::Splash,
        Sprite::Bubble,
        Sprite::Drop,
        Sprite::Paw,
        Sprite::Shoe,
    ];

    /// Returns the file that shows it, and the name of the object or of the texture in there.
    fn source(self) -> (&'static str, &'static str) {
        match self {
            Sprite::Sparkle => ("fx/shiny_sparks.prefab", "shiny_sparks"),
            Sprite::Ripple => ("fx/splash_mouse.prefab", "Ripple"),
            Sprite::Splash => ("fx/splash_mouse.prefab", "Splash"),
            Sprite::Bubble => ("fx/splash_mouse.prefab", "Bubbles"),
            Sprite::Drop => ("fx/shake_burst.prefab", "shake_burst"),
            Sprite::Paw => ("textures/fx/decal/paw_print.decal", "ColorTexture"),
            Sprite::Shoe => ("textures/fx/decal/shoe_print.decal", "ColorTexture"),
        }
    }

    fn read(self, folders: &Folders) -> Result<String, Error> {
        let (file, name) = self.source();
        if matches!(self, Sprite::Paw | Sprite::Shoe) {
            let print = folders.open(file, "print")?.json()?;
            let picture = texture(&print[name]).ok_or(Error::Missing("picture"))?;
            return Ok(picture.to_owned());
        }
        let prefab = folders.open(file, "prefab")?.json()?;
        let prefab = Prefab::new(&prefab["RootObject"]);
        let mut shown = prefab.all(SHOWN);
        let shown = shown.find(|(object, _)| object.value["Name"] == name);
        let picture = shown.and_then(|(_, component)| sprite(component));
        Ok(picture.ok_or(Error::Missing("picture"))?.to_owned())
    }
}

/// Returns the numbers of all pictures, and nothing for those that are broken.
pub(super) fn read_all(
    folders: &Folders,
    names: &mut Names,
    problems: &mut Vec<String>,
) -> Vec<Option<usize>> {
    let pictures = Sprite::ALL.map(|sprite| match sprite.read(folders) {
        Ok(picture) => Some(names.texture(&picture, Content::Colors)),
        Err(e) => {
            let (file, name) = sprite.source();
            problems.push(format!("{file}, {name}: {e}"));
            None
        }
    });
    pictures.into()
}
