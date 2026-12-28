//! Reads the binary form of data in models and materials, which the game calls KV3.
//!
//! All bytes are in one list, all numbers in others, and each value has a type at the end that says
//! from which list it comes.

use bytemuck::{CheckedBitPattern, NoUninit, Pod, Zeroable, checked};
use serde_json::{Map, Value};

use crate::error::Error;
use crate::resource::{Reader, read_at, slice, unpack};

/// Starts the only version that maps use.
const MAGIC: [u8; 4] = *b"\x023VK";
/// Is how deep values can be in each other, which ends broken files before the stack does.
const DEEPEST: usize = 64;

/// Starts a block, and has the sizes of all lists.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct Head {
    magic: [u8; 4],
    _id: [u8; 16],
    packing: u32,
    _packing_details: u32,
    /// Is how many bytes there are.
    bytes: u32,
    /// Is how many numbers with 4 bytes there are.
    ints: u32,
    /// Is how many numbers with 8 bytes there are.
    longs: u32,
    _more_counts: [u32; 2],
    /// Is how many bytes all lists have.
    size: u32,
    /// Is how many bytes they have in the file.
    packed: u32,
    _blocks: [u32; 2],
}

/// Says how all lists are packed.
#[repr(u32)]
#[derive(Clone, Copy, Debug, CheckedBitPattern, NoUninit)]
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "only the bytes of a file create most of them")
)]
enum Packing {
    Nothing = 0,
    Lz4 = 1,
}

/// Is the type of a value, with the number that it has in the file.
#[repr(u8)]
#[derive(Clone, Copy, Debug, CheckedBitPattern, NoUninit)]
#[expect(dead_code, reason = "only the bytes of a file create most of them")]
enum Kind {
    Null = 1,
    Bool = 2,
    Long = 3,
    UnsignedLong = 4,
    Double = 5,
    Text = 6,
    /// Has raw bytes, which are only used for physics.
    Bytes = 7,
    List = 8,
    Object = 9,
    /// Is a list whose values all have the same type.
    ListOfOne = 10,
    Int = 11,
    UnsignedInt = 12,
    True = 13,
    False = 14,
    IntZero = 15,
    IntOne = 16,
    DoubleZero = 17,
    DoubleOne = 18,
}

impl Kind {
    /// Says that a byte with flags follows.
    const HAS_FLAGS: u8 = 0x80;
    /// Has the bits of a type with flags that say which one it is.
    const BITS: u8 = 0x3f;
}

/// Reads a block, in which raw bytes are left out.
pub(crate) fn read(block: &[u8]) -> Result<Value, Error> {
    if !block.starts_with(&MAGIC) {
        return Err(Error::Unknown("data"));
    }
    let head: Head = read_at(block, 0)?;
    let data = slice(block, size_of::<Head>(), head.packed as usize)?;
    let unpacked;
    let data = match checked::try_cast(head.packing) {
        Ok(Packing::Nothing) => data,
        Ok(Packing::Lz4) => {
            unpacked = unpack(data, head.size as usize)?;
            &unpacked
        }
        Err(_) => return Err(Error::Unknown("data")),
    };
    let mut lists = Lists::new(&head, data)?;
    let kind = lists.kind()?;
    lists.value(kind, DEEPEST)
}

/// Has what is left of each list.
struct Lists<'a> {
    bytes: Reader<'a>,
    ints: Reader<'a>,
    longs: Reader<'a>,
    types: Reader<'a>,
    strings: Vec<String>,
    /// Is more than any list in the data can have.
    most: usize,
}

impl<'a> Lists<'a> {
    /// Finds all lists in unpacked data.
    fn new(head: &Head, data: &'a [u8]) -> Result<Self, Error> {
        let [bytes, ints, longs] = [head.bytes, head.ints, head.longs].map(|count| count as usize);
        let int_list = bytes.next_multiple_of(size_of::<u32>());
        let long_list = (int_list + ints * size_of::<u32>()).next_multiple_of(size_of::<u64>());
        let end = long_list + longs * size_of::<u64>();
        let mut lists = Lists {
            bytes: Reader::new(slice(data, 0, bytes)?),
            ints: Reader::new(slice(data, int_list, ints * size_of::<u32>())?),
            longs: Reader::new(slice(data, long_list, longs * size_of::<u64>())?),
            types: Reader::new(data.get(end..).ok_or(Error::Short)?),
            strings: Vec::new(),
            most: data.len(),
        };
        // The first number is how many strings there are, and types follow after them.
        for _ in 0..lists.ints.read::<u32>()? {
            lists.strings.push(lists.types.line()?);
        }
        Ok(lists)
    }

    /// Returns the type of the next value.
    fn kind(&mut self) -> Result<Kind, Error> {
        let mut kind: u8 = self.types.read()?;
        if kind & Kind::HAS_FLAGS != 0 {
            // Only the editor needs the flags.
            self.types.take(1)?;
            kind &= Kind::BITS;
        }
        checked::try_cast(kind).map_err(|_| Error::Unknown("data"))
    }

    fn string(&mut self) -> Result<String, Error> {
        let index: u32 = self.ints.read()?;
        if index == u32::MAX {
            return Ok(String::new());
        }
        let found = self.strings.get(index as usize);
        found.cloned().ok_or(Error::Unknown("data"))
    }

    fn count(&mut self) -> Result<usize, Error> {
        let count = self.ints.read::<u32>()? as usize;
        // Some values need no space at all, so nothing else would stop a broken count.
        (count <= self.most).then_some(count).ok_or(Error::Short)
    }

    fn value(&mut self, kind: Kind, depth: usize) -> Result<Value, Error> {
        let depth = depth.checked_sub(1).ok_or(Error::Unknown("data"))?;
        Ok(match kind {
            Kind::Null | Kind::Bytes => Value::Null,
            Kind::Bool => Value::from(self.bytes.read::<u8>()? != 0),
            Kind::Long => Value::from(self.longs.read::<i64>()?),
            Kind::UnsignedLong => Value::from(self.longs.read::<u64>()?),
            Kind::Double => Value::from(self.longs.read::<f64>()?),
            Kind::Text => Value::from(self.string()?),
            Kind::List => {
                let mut values = Vec::new();
                for _ in 0..self.count()? {
                    let kind = self.kind()?;
                    values.push(self.value(kind, depth)?);
                }
                Value::Array(values)
            }
            Kind::Object => {
                let mut fields = Map::new();
                for _ in 0..self.count()? {
                    let name = self.string()?;
                    let kind = self.kind()?;
                    fields.insert(name, self.value(kind, depth)?);
                }
                Value::Object(fields)
            }
            Kind::ListOfOne => {
                let count = self.count()?;
                let kind = self.kind()?;
                let values = (0..count).map(|_| self.value(kind, depth));
                Value::Array(values.collect::<Result<_, _>>()?)
            }
            Kind::Int => Value::from(self.ints.read::<i32>()?),
            Kind::UnsignedInt => Value::from(self.ints.read::<u32>()?),
            Kind::True => Value::from(true),
            Kind::False => Value::from(false),
            Kind::IntZero => Value::from(0),
            Kind::IntOne => Value::from(1),
            Kind::DoubleZero => Value::from(0.0),
            Kind::DoubleOne => Value::from(1.0),
        })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use bytemuck::bytes_of;
    use serde_json::json;

    use super::*;
    use crate::resource::tests::Packing as Form;

    /// Collects the lists while a value is written.
    #[derive(Default)]
    struct Writer {
        bytes: Vec<u8>,
        ints: Vec<u32>,
        longs: Vec<u64>,
        strings: Vec<String>,
        types: Vec<u8>,
    }

    impl Writer {
        fn string(&mut self, text: &str) {
            self.ints.push(self.strings.len() as u32);
            self.strings.push(text.to_owned());
        }

        fn write(&mut self, value: &Value) {
            match value {
                Value::Null => self.types.push(Kind::Null as u8),
                Value::Bool(is_true) => {
                    self.types.push(Kind::Bool as u8);
                    self.bytes.push(u8::from(*is_true));
                }
                Value::Number(number) if number.is_f64() => {
                    self.types.push(Kind::Double as u8);
                    self.longs.push(number.as_f64().unwrap().to_bits());
                }
                Value::Number(number) => {
                    // The flag has no meaning here, but has to be skipped.
                    self.types.extend([Kind::Int as u8 | Kind::HAS_FLAGS, 1]);
                    self.ints.push(number.as_i64().unwrap() as u32);
                }
                Value::String(text) => {
                    self.types.push(Kind::Text as u8);
                    self.string(text);
                }
                Value::Array(values) => {
                    self.types.push(Kind::List as u8);
                    self.ints.push(values.len() as u32);
                    values.iter().for_each(|value| self.write(value));
                }
                Value::Object(fields) => {
                    self.types.push(Kind::Object as u8);
                    self.ints.push(fields.len() as u32);
                    for (name, value) in fields {
                        self.string(name);
                        self.write(value);
                    }
                }
            }
        }
    }

    /// Writes a value in the form that the game uses.
    pub(crate) fn write(value: &Value, form: Form) -> Vec<u8> {
        let mut lists = Writer::default();
        lists.write(value);
        lists.ints.insert(0, lists.strings.len() as u32);
        let mut data = lists.bytes.clone();
        data.resize(data.len().next_multiple_of(4), 0);
        data.extend(lists.ints.iter().flat_map(|int| int.to_le_bytes()));
        data.resize(data.len().next_multiple_of(8), 0);
        data.extend(lists.longs.iter().flat_map(|long| long.to_le_bytes()));
        for text in &lists.strings {
            data.extend(text.as_bytes());
            data.push(0);
        }
        data.extend(&lists.types);
        let size = data.len();
        let packing = match form {
            Form::Packed => {
                data = lz4_flex::block::compress(&data);
                Packing::Lz4
            }
            Form::Plain => Packing::Nothing,
        };
        let head = Head {
            magic: MAGIC,
            packing: packing as u32,
            bytes: lists.bytes.len() as u32,
            ints: lists.ints.len() as u32,
            longs: lists.longs.len() as u32,
            size: size as u32,
            packed: data.len() as u32,
            ..Head::zeroed()
        };
        [bytes_of(&head), &data].concat()
    }

    #[test]
    fn reads_what_was_written() {
        let value = json!({
            "name": "rock",
            "parts": [1, -2, 2.5, true, null],
            "inner": { "empty": [], "is_solid": false },
        });
        assert_eq!(read(&write(&value, Form::Plain)).unwrap(), value);
        assert_eq!(read(&write(&value, Form::Packed)).unwrap(), value);
    }

    #[test]
    fn rejects_data_that_ends_too_early() {
        let block = write(&json!({ "parts": [1, 2, 3], "name": "rock" }), Form::Plain);
        for length in 0..block.len() {
            assert!(read(&block[..length]).is_err(), "{length} bytes");
        }
    }

    #[test]
    fn rejects_values_that_never_end() {
        let mut value = json!([]);
        for _ in 0..DEEPEST {
            value = json!([value]);
        }
        assert!(read(&write(&value, Form::Plain)).is_err());
    }
}
