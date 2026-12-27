//! Reads the binary form of data in models and materials, which the game calls KV3.
//!
//! All bytes are in one list, all numbers in others, and each value has a type at the end that says
//! from which list it comes.

use serde_json::{Map, Value};

use crate::resource::{Error, Reader, array_at, slice, u32_at, unpack};

/// Starts the only version that maps use.
const MAGIC: &[u8] = b"\x023VK";
/// Is where the sizes of all lists start, after the magic bytes and an id.
const HEAD: usize = 20;
/// Is how many bytes the sizes take.
const SIZES: usize = 44;
/// Is how deep values can be in each other, which ends broken files before the stack does.
const DEEPEST: usize = 64;

/// Reads a block, in which raw bytes are left out.
pub(crate) fn read(block: &[u8]) -> Result<Value, Error> {
    if !block.starts_with(MAGIC) {
        return Err(Error::Unknown("data"));
    }
    let number = |at: usize| Ok::<_, Error>(u32_at(block, HEAD + at)? as usize);
    let [bytes, ints, longs, size] = [number(8)?, number(12)?, number(16)?, number(28)?];
    let packed = number(32)?;
    let data = slice(block, HEAD + SIZES, packed)?;
    let unpacked;
    let data = match u32_at(block, HEAD)? {
        0 => data,
        1 => {
            unpacked = unpack(data, size)?;
            &unpacked
        }
        _ => return Err(Error::Unknown("data")),
    };

    let int_list = bytes.next_multiple_of(4);
    let long_list = (int_list + 4 * ints).next_multiple_of(8);
    let mut rest = Reader::new(data.get(long_list + 8 * longs..).ok_or(Error::Short)?);
    // The first number is how many strings there are, and values start after it.
    let count = u32_at(data, int_list)?;
    let mut strings = Vec::new();
    for _ in 0..count {
        strings.push(rest.line()?);
    }
    let mut lists = Lists {
        bytes: Reader::new(slice(data, 0, bytes)?),
        ints: Reader::new(slice(data, int_list, 4 * ints)?),
        longs: Reader::new(slice(data, long_list, 8 * longs)?),
        types: rest,
        strings,
        most: data.len(),
    };
    lists.ints.u32()?;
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

impl Lists<'_> {
    /// Returns the type of the next value.
    fn kind(&mut self) -> Result<u8, Error> {
        let kind = self.types.take(1)?[0];
        if kind & 0x80 == 0 {
            return Ok(kind);
        }
        // The highest bit says that a byte with flags follows, which only the editor needs.
        self.types.take(1)?;
        Ok(kind & 0x3f)
    }

    fn string(&mut self) -> Result<String, Error> {
        let index = self.ints.u32()?;
        if index == u32::MAX {
            return Ok(String::new());
        }
        let found = self.strings.get(index as usize);
        found.cloned().ok_or(Error::Unknown("data"))
    }

    fn count(&mut self) -> Result<usize, Error> {
        let count = self.ints.u32()? as usize;
        // Some values need no space at all, so nothing else would stop a broken count.
        (count <= self.most).then_some(count).ok_or(Error::Short)
    }

    fn long(&mut self) -> Result<[u8; 8], Error> {
        array_at(self.longs.take(8)?, 0)
    }

    fn value(&mut self, kind: u8, depth: usize) -> Result<Value, Error> {
        let depth = depth.checked_sub(1).ok_or(Error::Unknown("data"))?;
        Ok(match kind {
            // Raw bytes are only used for physics.
            1 | 7 => Value::Null,
            2 => Value::from(self.bytes.take(1)?[0] != 0),
            3 => Value::from(i64::from_le_bytes(self.long()?)),
            4 => Value::from(u64::from_le_bytes(self.long()?)),
            5 => Value::from(f64::from_le_bytes(self.long()?)),
            6 => Value::from(self.string()?),
            8 => {
                let mut values = Vec::new();
                for _ in 0..self.count()? {
                    let kind = self.kind()?;
                    values.push(self.value(kind, depth)?);
                }
                Value::Array(values)
            }
            9 => {
                let mut fields = Map::new();
                for _ in 0..self.count()? {
                    let name = self.string()?;
                    let kind = self.kind()?;
                    fields.insert(name, self.value(kind, depth)?);
                }
                Value::Object(fields)
            }
            10 => {
                let count = self.count()?;
                let kind = self.kind()?;
                let values = (0..count).map(|_| self.value(kind, depth));
                Value::Array(values.collect::<Result<_, _>>()?)
            }
            11 => Value::from(self.ints.u32()?.cast_signed()),
            12 => Value::from(self.ints.u32()?),
            13 => Value::from(true),
            14 => Value::from(false),
            15 => Value::from(0),
            16 => Value::from(1),
            17 => Value::from(0.0),
            18 => Value::from(1.0),
            _ => return Err(Error::Unknown("data")),
        })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use serde_json::json;

    use super::*;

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
                Value::Null => self.types.push(1),
                Value::Bool(is_true) => {
                    self.types.push(2);
                    self.bytes.push(u8::from(*is_true));
                }
                Value::Number(number) if number.is_f64() => {
                    self.types.push(5);
                    self.longs.push(number.as_f64().unwrap().to_bits());
                }
                Value::Number(number) => {
                    // The flag has no meaning here, but has to be skipped.
                    self.types.extend([11 | 0x80, 1]);
                    self.ints.push(number.as_i64().unwrap() as u32);
                }
                Value::String(text) => {
                    self.types.push(6);
                    self.string(text);
                }
                Value::Array(values) => {
                    self.types.push(8);
                    self.ints.push(values.len() as u32);
                    values.iter().for_each(|value| self.write(value));
                }
                Value::Object(fields) => {
                    self.types.push(9);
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
    pub(crate) fn write(value: &Value, is_packed: bool) -> Vec<u8> {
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
        if is_packed {
            data = lz4_flex::block::compress(&data);
        }
        let sizes = [
            u32::from(is_packed),
            0,
            lists.bytes.len() as u32,
            lists.ints.len() as u32,
            lists.longs.len() as u32,
            0,
            0,
            size as u32,
            data.len() as u32,
            0,
            0,
        ];
        let mut block = MAGIC.to_vec();
        block.resize(HEAD, 0);
        block.extend(sizes.iter().flat_map(|size| size.to_le_bytes()));
        block.extend(data);
        block
    }

    #[test]
    fn reads_what_was_written() {
        let value = json!({
            "name": "rock",
            "parts": [1, -2, 2.5, true, null],
            "inner": { "empty": [], "is_solid": false },
        });
        assert_eq!(read(&write(&value, false)).unwrap(), value);
        assert_eq!(read(&write(&value, true)).unwrap(), value);
    }

    #[test]
    fn rejects_data_that_ends_too_early() {
        let block = write(&json!({ "parts": [1, 2, 3], "name": "rock" }), false);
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
        assert!(read(&write(&value, false)).is_err());
    }
}
