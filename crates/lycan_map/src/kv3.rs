//! Reads and writes the binary form of data in models and materials, which the game calls KV3.

use std::borrow::Cow;

use bytemuck::{Pod, Zeroable, bytes_of};
use heatel::kv3::{Value, decode};

use crate::error::Error;
use crate::resource::read_at;

/// Starts the only version that maps use.
const MAGIC: [u8; 4] = *b"\x023VK";
/// Is the packing of blocks that are packed with LZ4.
const LZ4: u32 = 1;
/// Starts the oldest version, which has each value right after its type.
const PLAIN: [u8; 4] = *b"VKV\x03";
/// Is the id of its form without any packing.
const UNPACKED: [u8; 16] = [
    0x00, 0x05, 0x86, 0x1b, 0xd8, 0xf7, 0xc1, 0x40, 0xad, 0x82, 0x75, 0xa4, 0x82, 0x67, 0xe7, 0x14,
];

/// Starts a block.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct Head {
    magic: [u8; 4],
    _id: [u8; 16],
    packing: u32,
    /// Has no meaning with LZ4, where some files of the game have any number.
    dictionary: u16,
    frame: u16,
}

/// Is a value to write, because those of `heatel` can only be read.
#[derive(Debug)]
pub(crate) enum Data<'a> {
    Int(i64),
    Float(f32),
    Text(&'a str),
    Blob(&'a [u8]),
    List(Vec<Data<'a>>),
    Object(Vec<(&'a str, Data<'a>)>),
}

impl<'a> Data<'a> {
    /// Adds this to a block, whose texts go into a list of their own.
    fn add(&self, block: &mut Vec<u8>, texts: &mut Vec<&'a str>) {
        // Texts are the number that they have in their list, and all others start with their length.
        let mut start = |kind: u8, number: usize| {
            block.push(kind);
            block.extend((number as u32).to_le_bytes());
        };
        match self {
            Data::Int(number) => {
                block.push(3);
                block.extend(number.to_le_bytes());
            }
            Data::Float(number) => {
                block.push(5);
                block.extend(f64::from(*number).to_le_bytes());
            }
            Data::Text(text) => {
                start(6, texts.len());
                texts.push(text);
            }
            Data::Blob(bytes) => {
                start(7, bytes.len());
                block.extend(*bytes);
            }
            Data::List(values) => {
                start(8, values.len());
                values.iter().for_each(|value| value.add(block, texts));
            }
            Data::Object(fields) => {
                start(9, fields.len());
                for (name, value) in fields {
                    block.extend((texts.len() as u32).to_le_bytes());
                    texts.push(name);
                    value.add(block, texts);
                }
            }
        }
    }
}

/// Writes a block in the oldest version, which is the simplest one that the game still reads.
pub(crate) fn write(root: &Data) -> Vec<u8> {
    let (mut values, mut texts) = (Vec::new(), Vec::new());
    root.add(&mut values, &mut texts);
    // The id of what is in the block has no meaning.
    let mut block = [&PLAIN[..], &UNPACKED, &[0; 16]].concat();
    block.extend((texts.len() as u32).to_le_bytes());
    for text in texts {
        block.extend(text.as_bytes());
        block.push(0);
    }
    block.extend(values);
    block.extend(u32::MAX.to_le_bytes());
    block
}

/// Reads a block.
pub(crate) fn read(block: &[u8]) -> Result<Value, Error> {
    Ok(decode(&cleaned(block))?.root)
}

/// Clears the number for a dictionary, because `heatel` rejects any that LZ4 can't have.
fn cleaned(block: &[u8]) -> Cow<'_, [u8]> {
    match read_at::<Head>(block, 0) {
        Ok(head) if head.magic == MAGIC && head.packing == LZ4 && head.dictionary != 0 => {
            let head = Head {
                dictionary: 0,
                ..head
            };
            let head = bytes_of(&head);
            Cow::Owned([head, &block[head.len()..]].concat())
        }
        _ => Cow::Borrowed(block),
    }
}

/// Returns the values of a list in an object, or none for anything else.
pub(crate) fn list<'a>(object: &'a Value, name: &str) -> &'a [Value] {
    let list = object.get(name).and_then(Value::as_array);
    list.unwrap_or_default()
}

/// Returns a number in an object that counts something.
pub(crate) fn number(object: &Value, name: &str) -> Option<usize> {
    usize::try_from(object.get(name)?.as_u64()?).ok()
}

/// Returns a number in an object that measures something.
pub(crate) fn float(object: &Value, name: &str) -> Option<f32> {
    real(object.get(name)?)
}

/// Returns the numbers of a list, if there are as many.
pub(crate) fn numbers<const N: usize>(list: &Value) -> Option<[f32; N]> {
    let numbers = list.as_array()?.iter().map(real);
    numbers.collect::<Option<Vec<_>>>()?.try_into().ok()
}

/// Returns a number, unless it is infinite or none.
pub(crate) fn real(number: &Value) -> Option<f32> {
    Some(number.as_f64()? as f32).filter(|number| number.is_finite())
}

/// Returns the name of a file, which most files have next to its id.
pub(crate) fn name(value: &Value) -> Option<&str> {
    value.get("Path").unwrap_or(value).as_str()
}

/// Returns the name of a file in an object.
pub(crate) fn path<'a>(object: &'a Value, field: &str) -> Option<&'a str> {
    name(object.get(field)?)
}

#[cfg(test)]
pub(crate) mod tests {
    use serde_json::{Value as Json, json};

    use super::*;
    use crate::resource::tests::Packing;

    /// Follows after the types.
    const END: u32 = 0xffee_dd00;
    /// Is how many bytes the game packs at once.
    const FRAME: u16 = 16_384;

    /// Collects the lists while a value is written.
    #[derive(Default)]
    struct Writer {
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

        fn write(&mut self, value: &Json) {
            match value {
                Json::Null => self.types.push(1),
                Json::Bool(is_true) => self.types.push(if *is_true { 13 } else { 14 }),
                Json::Number(number) if number.is_f64() => {
                    self.types.push(5);
                    self.longs.push(number.as_f64().unwrap().to_bits());
                }
                Json::Number(number) => {
                    self.types.push(11);
                    self.ints.push(number.as_i64().unwrap() as u32);
                }
                Json::String(text) => {
                    self.types.push(6);
                    self.string(text);
                }
                Json::Array(values) => {
                    self.types.push(8);
                    self.ints.push(values.len() as u32);
                    values.iter().for_each(|value| self.write(value));
                }
                Json::Object(fields) => {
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
    pub(crate) fn write(value: &Json, packing: Packing) -> Vec<u8> {
        let mut lists = Writer::default();
        lists.write(value);
        lists.ints.insert(0, lists.strings.len() as u32);
        let ints = lists.ints.iter().flat_map(|int| int.to_le_bytes());
        let mut data: Vec<u8> = ints.collect();
        data.resize(data.len().next_multiple_of(8), 0);
        data.extend(lists.longs.iter().flat_map(|long| long.to_le_bytes()));
        let start = data.len();
        for text in &lists.strings {
            data.extend(text.as_bytes());
            data.push(0);
        }
        data.extend(&lists.types);
        let types = data.len() - start;
        data.extend(END.to_le_bytes());
        let size = data.len();
        let mut head = Head {
            magic: MAGIC,
            ..Head::zeroed()
        };
        if packing == Packing::Packed {
            data = lz4_flex::block::compress(&data);
            // Some files of the game have such a number.
            (head.packing, head.dictionary, head.frame) = (LZ4, 42, FRAME);
        }
        let lengths = [0, lists.ints.len(), lists.longs.len(), types, 0, size];
        let counts = lengths.into_iter().chain([data.len(), 0, 0]);
        let counts = counts.flat_map(|count| (count as u32).to_le_bytes());
        let mut block = bytes_of(&head).to_vec();
        block.extend(counts);
        block.extend(data);
        block
    }

    #[test]
    fn reads_what_was_written() {
        let value = json!({ "name": "rock", "parts": [1, -2, 2.5, true, null] });
        for packing in [Packing::Plain, Packing::Packed] {
            let read = read(&write(&value, packing)).unwrap();
            assert_eq!(read.get("name").and_then(Value::as_str), Some("rock"));
            let parts = [
                Value::Int(1),
                Value::Int(-2),
                Value::Float(2.5),
                Value::Bool(true),
                Value::Null,
            ];
            assert_eq!(read.get("parts"), Some(&Value::Array(parts.into())));
        }
    }

    #[test]
    fn reads_what_the_game_gets() {
        let corners = Data::List(vec![Data::Float(0.5), Data::Int(-3)]);
        let part = Data::Object(vec![
            ("m_Vertices", Data::Blob(b"\0\x01\xff")),
            ("corners", corners),
        ]);
        let root = Data::Object(vec![("m_name", Data::Text("rock")), ("part", part)]);
        let block = super::write(&root);
        let read = read(&block).unwrap();
        assert_eq!(read.get("m_name").and_then(Value::as_str), Some("rock"));
        let part = read.get("part").unwrap();
        let bytes = part.get("m_Vertices").and_then(Value::as_blob);
        assert_eq!(bytes, Some(&b"\0\x01\xff"[..]));
        assert_eq!(list(part, "corners"), [Value::Float(0.5), Value::Int(-3)]);
    }

    #[test]
    fn rejects_data_that_ends_too_early() {
        let value = json!({ "parts": [1, 2, 3], "name": "rock" });
        for packing in [Packing::Plain, Packing::Packed] {
            let block = write(&value, packing);
            for length in 0..block.len() {
                assert!(read(&block[..length]).is_err(), "{length} bytes");
            }
        }
    }

    #[test]
    fn rejects_values_that_never_end() {
        let mut lists = json!([]);
        for _ in 0..300 {
            lists = json!([lists]);
        }
        assert!(read(&write(&lists, Packing::Plain)).is_err());
    }
}
