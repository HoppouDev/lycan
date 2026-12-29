//! Finds what is in a prefab of a character.

use glam::Affine3A;
use serde_json::Value;

use crate::error::Error;
use crate::json::{list, transform};

/// Is an object in a prefab.
#[derive(Debug)]
pub(super) struct Object<'a> {
    pub(super) value: &'a Value,
    /// Is where it is, seen from the whole prefab.
    pub(super) place: Affine3A,
    /// Says whether it and all objects around it are on.
    pub(super) is_on: bool,
}

/// Has all objects of a prefab.
///
/// Others that it names are left out, because no character looks different with them.
#[derive(Debug, Default)]
pub(super) struct Prefab<'a>(Vec<Object<'a>>);

impl<'a> Prefab<'a> {
    /// Finds all objects in the first one of a prefab.
    pub(super) fn new(root: &'a Value) -> Self {
        let mut prefab = Prefab::default();
        prefab.add(root, Affine3A::IDENTITY, true);
        prefab
    }

    fn add(&mut self, value: &'a Value, place: Affine3A, is_on: bool) {
        let is_on = is_on && value["Enabled"] != false;
        self.0.push(Object {
            value,
            place,
            is_on,
        });
        for child in list(&value["Children"]) {
            self.add(child, place * transform(child), is_on);
        }
    }

    /// Returns all objects.
    pub(super) fn objects(&self) -> &[Object<'a>] {
        &self.0
    }

    /// Returns the object to which something in the prefab points.
    pub(super) fn object(&self, reference: &Value) -> Option<&Object<'a>> {
        let id = reference["go"].as_str()?;
        self.0.iter().find(|object| object.value["__guid"] == id)
    }

    /// Returns the component to which something in the prefab points.
    pub(super) fn component(&self, reference: &Value) -> Option<&'a Value> {
        let id = reference["component_id"].as_str()?;
        let mut components = list(&self.object(reference)?.value["Components"]).iter();
        components.find(|component| component["__guid"] == id)
    }

    /// Returns all components of a kind that are on, with their objects.
    pub(super) fn all(&self, kind: &str) -> impl Iterator<Item = (&Object<'a>, &'a Value)> {
        let objects = self.0.iter().filter(|object| object.is_on);
        objects.flat_map(move |object| {
            let components = list(&object.value["Components"]).iter();
            let components = components.filter(move |component| {
                component["__type"] == kind && component["__enabled"] != false
            });
            components.map(move |component| (object, component))
        })
    }

    /// Returns the first component of a kind that is on.
    pub(super) fn first(&self, kind: &'static str) -> Result<&'a Value, Error> {
        let first = self.all(kind).next().map(|(_, component)| component);
        first.ok_or(Error::Missing(kind))
    }
}
