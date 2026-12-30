//! Finds the pictures of small effects around characters, such as sparkles.

use super::prefab::Prefab;
use crate::error::Error;
use crate::folders::Folders;
use crate::json::sprite;
use crate::names::Names;
use crate::texture::Content;

/// Is the component that shows a picture on particles.
const SHOWN: &str = "Sandbox.ParticleSpriteRenderer";

/// Is the picture of a small effect.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Sprite {
    /// Shows a sparkle on a shiny fish.
    Sparkle,
}

impl Sprite {
    /// Are all pictures, in the order of their numbers.
    pub const ALL: [Sprite; 1] = [Sprite::Sparkle];

    /// Returns the prefab that shows it, and the name of the object in there.
    fn source(self) -> (&'static str, &'static str) {
        match self {
            Sprite::Sparkle => ("fx/shiny_sparks.prefab", "shiny_sparks"),
        }
    }

    fn read(self, folders: &Folders) -> Result<String, Error> {
        let (prefab, name) = self.source();
        let prefab = folders.open(prefab, "prefab")?.json()?;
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
            problems.push(format!("{}: {e}", sprite.source().0));
            None
        }
    });
    pictures.into()
}
