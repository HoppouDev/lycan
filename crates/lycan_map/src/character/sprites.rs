//! Finds the pictures of small effects around characters, such as sparkles.

use super::prefab::Prefab;
use crate::error::Error;
use crate::folders::Folders;
use crate::json::sprite;
use crate::names::Names;
use crate::texture::Content;

/// Is the component that shows a picture on particles.
const SHOWN: &str = "Sandbox.ParticleSpriteRenderer";

/// Is the picture with which the engine lets things vanish pixel by pixel.
const NOISE: &str = "textures/dev/blue_noise_256.vtex";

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
    /// Has random numbers, which say which pixels of a ball of dust vanish first.
    Noise,
    /// Is a piece of the top of a dandelion.
    Fluff,
    /// Is a line that shows how fast someone flies away.
    Line,
}

impl Sprite {
    /// Are all pictures, in the order of their numbers.
    pub const ALL: [Sprite; 8] = [
        Sprite::Sparkle,
        Sprite::Ripple,
        Sprite::Splash,
        Sprite::Bubble,
        Sprite::Drop,
        Sprite::Noise,
        Sprite::Fluff,
        Sprite::Line,
    ];

    /// Returns what its texture has.
    fn content(self) -> Content {
        match self {
            Sprite::Noise => Content::Numbers,
            _ => Content::Colors,
        }
    }

    /// Returns the file that shows it, and the name of the object in there.
    fn source(self) -> (&'static str, &'static str) {
        match self {
            Sprite::Noise => (NOISE, "texture"),
            Sprite::Sparkle => ("fx/shiny_sparks.prefab", "shiny_sparks"),
            Sprite::Ripple => ("fx/splash_mouse.prefab", "Ripple"),
            Sprite::Splash => ("fx/splash_mouse.prefab", "Splash"),
            Sprite::Bubble => ("fx/splash_mouse.prefab", "Bubbles"),
            Sprite::Fluff => ("prefabs/gameplay/entities/dandelion.prefab", "FluffFx"),
            Sprite::Line => (
                "prefabs/gameplay/entities/dandelionspawn.prefab",
                "SpeedLines",
            ),
            Sprite::Drop => ("fx/shake_burst.prefab", "shake_burst"),
        }
    }

    fn read(self, folders: &Folders) -> Result<String, Error> {
        if self == Sprite::Noise {
            return Ok(NOISE.to_owned());
        }
        let (file, name) = self.source();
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
        Ok(picture) => Some(names.texture(&picture, sprite.content())),
        Err(e) => {
            let (file, name) = sprite.source();
            problems.push(format!("{file}, {name}: {e}"));
            None
        }
    });
    pictures.into()
}
