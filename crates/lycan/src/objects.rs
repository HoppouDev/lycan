//! Reads objects of the game by the names of their fields.
//!
//! Updates often move the fields of a gamemode's classes, so these have no struct in `types`.

use std::any::TypeId;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use mat::bytemuck::{AnyBitPattern, pod_read_unaligned};
use mat::{Addr, Error, Map, Memory, Process, Result, Row, inspect};

use crate::error;
use crate::types::mirror::{Mirror, check_items};

/// Is how many bytes of an object are searched for fields, which is more than any class here has.
const LONGEST: usize = 0x1000;
/// Clears the bits with which the garbage collector marks objects for a moment.
const UNMARKED: u64 = !7;

/// Has a map of the game, and remembers the classes that were looked up with it.
#[derive(Debug, Default)]
pub(crate) struct Objects {
    pub(crate) map: Map,
    /// Has each class by what its objects start with, which stays in place unlike the objects.
    classes: RefCell<HashMap<u64, Arc<Class>>>,
    /// Has the mirrored items that were checked with it.
    checked: RefCell<HashSet<TypeId>>,
}

/// Knows where the objects of a class have their fields.
#[derive(Debug)]
struct Class {
    fields: HashMap<String, usize>,
    /// Is where the last field ends.
    size: usize,
}

/// Holds an object as it was at one moment.
#[derive(Debug)]
pub(crate) struct Object {
    at: Addr,
    class: Arc<Class>,
    bytes: Vec<u8>,
}

impl Objects {
    pub(crate) fn new(map: Map) -> Self {
        Objects {
            map,
            ..Objects::default()
        }
    }

    /// Checks what an array has in each place as [`check_items`] does, but only once.
    ///
    /// # Errors
    ///
    /// Fails when a game update moved a field, or when the game can't be read.
    pub(crate) fn check_items<T: Mirror>(
        &self,
        sbox: &Process,
        array: impl Into<Addr>,
    ) -> error::Result<()> {
        if !self.checked.borrow().contains(&TypeId::of::<T>()) {
            check_items::<T>(sbox, &self.map, array.into())?;
            self.checked.borrow_mut().insert(TypeId::of::<T>());
        }
        Ok(())
    }

    /// Reads the whole object at `at`.
    ///
    /// # Errors
    ///
    /// Fails when the object is null or was moved, or for good once s&box is gone.
    pub(crate) fn read(&self, sbox: &Process, at: impl Into<Addr>) -> Result<Object> {
        let at = at.into();
        let start = sbox.read::<u64>(at)? & UNMARKED;
        let known = self.classes.borrow().get(&start).map(Arc::clone);
        let class = match known {
            Some(class) => class,
            None => Arc::new(Class::of(sbox, &self.map, at)?),
        };
        let bytes = sbox.read_bytes(at, class.size)?;
        self.keep(start, Object { at, class, bytes })
    }

    /// Returns an object and remembers its class, if it still starts like before its class was looked up.
    fn keep(&self, start: u64, object: Object) -> Result<Object> {
        // The game can put something else there between two reads, whose class would be the wrong one.
        let found = object.bytes.first_chunk();
        let found = found.map(|start| u64::from_le_bytes(*start) & UNMARKED);
        if found != Some(start) {
            let at = object.at;
            return Err(Error::NoObject(format!("the object at {at} was moved")));
        }
        let mut classes = self.classes.borrow_mut();
        classes
            .entry(start)
            .or_insert_with(|| Arc::clone(&object.class));
        Ok(object)
    }
}

impl Class {
    /// Looks up the class of the object at `at`.
    fn of(sbox: &Process, map: &Map, at: Addr) -> Result<Self> {
        let rows = inspect(sbox, map, &[at], LONGEST)?;
        let size = |row: &Row| row.cells.first().map_or(0, |cell| cell.bytes.len());
        let ends = rows.iter().map(|row| row.offset as usize + size(row));
        let size = ends.max().unwrap_or_default();
        let fields = rows.into_iter();
        let fields = fields.filter_map(|row| Some((row.name?, row.offset as usize)));
        let fields: HashMap<_, _> = fields.collect();
        // Whatever is no object has no names, and remembering it would hide the real class.
        match fields.is_empty() {
            true => Err(Error::NoObject(format!("there is no object at {at}"))),
            false => Ok(Class { fields, size }),
        }
    }
}

impl Object {
    /// Returns where the object was, which only holds until the garbage collector moves it.
    pub(crate) fn at(&self) -> Addr {
        self.at
    }

    /// Returns the field that has this name in the game's code.
    ///
    /// # Errors
    ///
    /// Fails when the class has no such field, or ends before `T` does.
    pub(crate) fn get<T: AnyBitPattern>(&self, field: &str) -> Result<T> {
        let start = self.class.fields.get(field);
        let bytes = start.and_then(|start| self.bytes.get(*start..start + size_of::<T>()));
        bytes
            .map(pod_read_unaligned)
            .ok_or_else(|| Error::NoObject(format!("no field {field}")))
    }

    /// Returns the `bool` that has this name in the game's code.
    ///
    /// # Errors
    ///
    /// Fails when the class has no such field.
    pub(crate) fn is(&self, field: &str) -> Result<bool> {
        Ok(self.get::<u8>(field)? != 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fields_are_found_by_name_and_others_are_an_error() {
        let fields = [("Stage", 8), ("Place.X", 12)];
        let numbers = [
            0,
            0,
            4,
            1.5f32.to_bits(),
            2.5f32.to_bits(),
            3.5f32.to_bits(),
        ];
        let object = Object {
            at: Addr::default(),
            class: Arc::new(Class {
                fields: fields.map(|(name, at)| (name.to_owned(), at)).into(),
                size: size_of_val(&numbers),
            }),
            bytes: numbers.iter().flat_map(|n: &u32| n.to_le_bytes()).collect(),
        };
        assert_eq!(object.get::<i32>("Stage").unwrap(), 4);
        assert!(object.is("Stage").unwrap());
        assert_eq!(object.get::<[f32; 3]>("Place.X").unwrap(), [1.5, 2.5, 3.5]);
        let error = object.get::<i32>("Bait").unwrap_err();
        assert_eq!(error.to_string(), "no field Bait");
        assert!(object.get::<[f32; 4]>("Place.X").is_err());
    }

    #[test]
    fn only_an_object_that_stayed_tells_its_class() {
        let objects = Objects::default();
        let object = |start: u64| Object {
            at: Addr::default(),
            class: Arc::new(Class {
                fields: HashMap::new(),
                size: size_of::<u64>(),
            }),
            bytes: start.to_le_bytes().into(),
        };
        assert!(objects.keep(0x10, object(0x20)).is_err());
        assert!(objects.classes.borrow().is_empty());
        // The garbage collector marks objects with the lowest bits.
        assert!(objects.keep(0x10, object(0x11)).is_ok());
        assert!(objects.classes.borrow().contains_key(&0x10));
    }
}
