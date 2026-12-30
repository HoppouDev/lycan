//! Gives each material and texture of a map a number.

use std::collections::HashMap;

use crate::error::Error;
use crate::folders::Folders;
use crate::material::{Material, Paint, Pictures};
use crate::texture::Content;

/// Has all materials and textures that a map needs, each of them once.
#[derive(Debug, Default)]
pub(crate) struct Names {
    /// Has nothing for materials that are left out.
    paints: HashMap<String, Option<(usize, Paint)>>,
    materials: Vec<Material>,
    /// Are the names of textures, and what their pixels stand for.
    textures: Vec<(String, Content)>,
    /// Are the pictures for faces, without which those are left out.
    face: Option<Pictures<String>>,
}

impl Names {
    /// Creates an empty list for materials of which some are faces with these pictures.
    pub(crate) fn with_face(face: Option<Pictures<String>>) -> Self {
        Names {
            face,
            ..Names::default()
        }
    }

    /// Returns the number of a texture.
    pub(crate) fn texture(&mut self, name: &str, content: Content) -> usize {
        let mut known = self.textures.iter();
        let known = known.position(|(known, other)| known == name && *other == content);
        known.unwrap_or_else(|| {
            self.textures.push((name.to_owned(), content));
            self.textures.len() - 1
        })
    }

    /// Returns the number of a material and how it changes meshes, unless it can't be shown.
    ///
    /// A broken material gets a simple color, and is added to the problems.
    pub(crate) fn material(
        &mut self,
        folders: &Folders,
        name: &str,
        problems: &mut Vec<String>,
    ) -> Option<&(usize, Paint)> {
        if !self.paints.contains_key(name) {
            let paint = Paint::read(folders, name, self.face.as_ref());
            let paint = paint.unwrap_or_else(|e: Error| {
                problems.push(format!("{name}: {e}"));
                Some(Paint::default())
            });
            let paint = paint.map(|paint| {
                let mut number = |name: &String, content| Some(self.texture(name, content));
                let material = paint.material.with(&mut number);
                self.materials.push(material);
                (self.materials.len() - 1, paint)
            });
            self.paints.insert(name.to_owned(), paint);
        }
        self.paints.get(name)?.as_ref()
    }

    /// Adds a copy of a material, and returns its number with the copy.
    pub(crate) fn copy(&mut self, number: usize) -> (usize, &mut Material) {
        let copy = self.materials[number].clone();
        self.materials.push(copy);
        let last = self.materials.len() - 1;
        (last, &mut self.materials[last])
    }

    /// Returns all materials, and the names of all textures with what their pixels stand for.
    pub(crate) fn into_parts(self) -> (Vec<Material>, Vec<(String, Content)>) {
        (self.materials, self.textures)
    }
}
