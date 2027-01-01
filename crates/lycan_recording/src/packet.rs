//! Packs half a minute of a recording into a part of its file, and finds these parts again.

use std::io::{self, Read, Write};
use std::mem::offset_of;

use bytemuck::{Pod, Zeroable, bytes_of, pod_read_unaligned};
use crc32fast::Hasher;
use flate2::Compression;
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;

use crate::capture::Captures;
use crate::columns;
use crate::format::Entry;
use crate::time::UnixTime;

/// Is at the start of each packet, and hardly ever anywhere else.
const MARK: [u8; 8] = [0x8b, b'L', b'Y', b'C', b'N', 0x0d, 0x0a, 0x1a];
/// Is more than one byte can become, which keeps a broken file from taking all of the memory.
const MOST: usize = 2000;
/// Is the size of the length that ends a packet.
pub(crate) const TAIL: usize = size_of::<u32>();

/// Is the size of the start of a packet.
pub(crate) const HEAD: usize = size_of::<Head>();

/// Starts a packet.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(crate) struct Head {
    mark: [u8; 8],
    /// Is the unix time of the first capture in milliseconds.
    begin: u64,
    /// Is that of the last one.
    end: u64,
    /// Is the CRC-32 of the whole packet with 0 in this place.
    check: u32,
    /// Are how many bytes the maps and the three lists have.
    sizes: [u32; 4],
    /// Are how many slots the lists have in memory.
    slots: [u32; List::ALL.len()],
}

/// Is one of the three lists in a packet.
#[derive(Clone, Copy, Debug)]
pub(crate) enum List {
    Places,
    Changes,
    Things,
}

impl List {
    pub(crate) const ALL: [List; 3] = [List::Places, List::Changes, List::Things];
}

/// Has the captures of a list with the names that are new in it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Part {
    pub(crate) captures: Captures,
    /// Is the id of the first of these names.
    pub(crate) first: usize,
    pub(crate) names: Vec<String>,
}

/// Is a whole packet in the bytes of a file.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Packet<'a> {
    head: Head,
    body: &'a [u8],
}

/// Packs lists, of which the places have a capture at least.
pub(crate) fn pack(maps: &[String], parts: [&Part; 3]) -> io::Result<Vec<u8>> {
    let places = &parts[List::Places as usize].captures;
    let time = |index: usize| places.get(index).0.time().as_millis();
    let maps: String = maps.iter().flat_map(|map| [map, "\n"]).collect();
    let mut head = Head {
        mark: MARK,
        begin: time(0),
        end: time(places.len() - 1),
        check: 0,
        sizes: [maps.len() as u32, 0, 0, 0],
        slots: parts.map(|part| (part.captures.as_bytes().len() / size_of::<Entry>()) as u32),
    };
    let mut packet = bytes_of(&head).to_vec();
    packet.extend(maps.as_bytes());
    for (list, part) in List::ALL.into_iter().zip(parts) {
        let start = packet.len();
        let mut encoder = DeflateEncoder::new(&mut packet, Compression::default());
        encoder.write_all(&part.bytes(list))?;
        encoder.finish()?;
        head.sizes[1 + list as usize] = (packet.len() - start) as u32;
    }
    packet.extend(((packet.len() + TAIL) as u32).to_le_bytes());
    packet[..HEAD].copy_from_slice(bytes_of(&head));
    let check = crc32fast::hash(&packet);
    let at = offset_of!(Head, check);
    packet[at..at + size_of::<u32>()].copy_from_slice(&check.to_le_bytes());
    Ok(packet)
}

impl Part {
    /// Returns everything of a list before it gets smaller.
    fn bytes(&self, list: List) -> Vec<u8> {
        let names: String = self.names.iter().flat_map(|name| [name, "\n"]).collect();
        let mut bytes = Vec::with_capacity(names.len() + self.captures.as_bytes().len() + 64);
        bytes.extend((self.first as u32).to_le_bytes());
        bytes.extend((names.len() as u32).to_le_bytes());
        bytes.extend(names.as_bytes());
        match list {
            // Changes are all so different that their order does not matter.
            List::Changes => bytes.extend(self.captures.as_bytes()),
            List::Places | List::Things => columns::pack(&self.captures, &mut bytes),
        }
        bytes
    }
}

impl<'a> Packet<'a> {
    /// Returns the packet at the start of some bytes with its size, unless it is broken.
    pub(crate) fn read(bytes: &'a [u8]) -> Option<(Self, usize)> {
        let head: Head = pod_read_unaligned(bytes.get(..HEAD)?);
        let size = Packet::size(bytes)?;
        let packet = bytes.get(..size)?;
        let (head_bytes, rest) = packet.split_at(HEAD);
        let (body, tail) = rest.split_at(rest.len() - TAIL);
        if tail != (size as u32).to_le_bytes() {
            return None;
        }
        let at = offset_of!(Head, check);
        let mut hasher = Hasher::new();
        hasher.update(&head_bytes[..at]);
        hasher.update(&[0; size_of::<u32>()]);
        hasher.update(&head_bytes[at + size_of::<u32>()..]);
        hasher.update(rest);
        (hasher.finalize() == head.check).then_some((Packet { head, body }, size))
    }

    /// Returns the size of the packet that starts here, of which the first bytes are enough.
    pub(crate) fn size(bytes: &[u8]) -> Option<usize> {
        let head: Head = pod_read_unaligned(bytes.get(..HEAD)?);
        let body = head.sizes.iter().map(|size| *size as usize).sum::<usize>();
        (head.mark == MARK).then_some(HEAD + body + TAIL)
    }

    /// Returns when the first and the last capture were taken.
    pub(crate) fn times(&self) -> [UnixTime; 2] {
        [self.head.begin, self.head.end].map(UnixTime::from_millis)
    }

    /// Returns the names of all maps until then.
    pub(crate) fn maps(&self) -> Vec<String> {
        lines(&self.body[..self.head.sizes[0] as usize])
    }

    /// Counts the slots that a list needs, which are never more than its bytes can have.
    pub(crate) fn slots(&self, list: List) -> usize {
        let slots = self.head.slots[list as usize] as usize;
        slots.min(self.list(list).len() * MOST / size_of::<Entry>())
    }

    fn list(&self, list: List) -> &'a [u8] {
        let sizes = self.head.sizes.map(|size| size as usize);
        let start = sizes[..=list as usize].iter().sum::<usize>();
        &self.body[start..start + sizes[1 + list as usize]]
    }

    /// Reads a list into as many slots as it needs, and returns its new names with the id of the first.
    pub(crate) fn unpack(&self, list: List, slots: &mut [Entry]) -> Option<(usize, Vec<String>)> {
        let packed = self.list(list);
        let mut bytes = Vec::new();
        let most = (packed.len() * MOST) as u64;
        let mut decoder = DeflateDecoder::new(packed).take(most);
        decoder.read_to_end(&mut bytes).ok()?;
        let (numbers, rest) = bytes.split_at_checked(8)?;
        let [first, size]: [u32; 2] = pod_read_unaligned(numbers);
        let (names, rest) = rest.split_at_checked(size as usize)?;
        match list {
            List::Changes => {
                let slots: &mut [u8] = bytemuck::cast_slice_mut(slots);
                (slots.len() == rest.len()).then(|| slots.copy_from_slice(rest))?;
            }
            List::Places | List::Things => columns::unpack(rest, slots)?,
        }
        Some((first as usize, lines(names)))
    }
}

/// Returns all whole packets, and how many bytes belong to none of them.
pub(crate) fn find_all(bytes: &[u8]) -> (Vec<Packet<'_>>, usize) {
    let mut found: Vec<Packet> = Vec::new();
    let mut skipped = 0;
    let mut at = 0;
    let mut is_lost = false;
    while at < bytes.len() {
        let Some((packet, size)) = Packet::read(&bytes[at..]) else {
            let mut rest = bytes[at + 1..].windows(MARK.len());
            let next = rest.position(|window| window == MARK);
            let step = next.map_or(bytes.len() - at, |next| next + 1);
            (at, skipped, is_lost) = (at + step, skipped + step, true);
            continue;
        };
        at += size;
        // A recorder that was stopped may have left the small packets that this one replaced.
        let last = found.last().map(|last| last.head.end);
        let begin = packet.head.begin;
        if last.is_some_and(|last| begin < last || (is_lost && begin == last)) {
            is_lost = true;
            continue;
        }
        is_lost = false;
        found.push(packet);
    }
    (found, skipped)
}

/// Returns the lines of a text, in which nobody knows what a broken letter was.
fn lines(text: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(text);
    text.lines().map(str::to_owned).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::samples::captures;

    /// Takes numbers from the start of some bytes, as another program would read them.
    fn take<const COUNT: usize>(bytes: &mut &[u8]) -> [u32; COUNT] {
        let (numbers, rest) = bytes.split_at(4 * COUNT);
        *bytes = rest;
        std::array::from_fn(|index| {
            let number = &numbers[4 * index..4 * index + 4];
            u32::from_le_bytes(number.try_into().unwrap())
        })
    }

    #[test]
    fn a_packet_has_the_documented_bytes() {
        let here = [(0, glam::Vec3::ZERO), (1, glam::Vec3::ZERO)];
        let places = Part {
            captures: captures(&[(1_798_227_518_123, 0, &here)]),
            first: 5,
            names: vec!["me".to_owned(), "you".to_owned()],
        };
        let changes = Part {
            captures: places.captures.clone(),
            ..Part::default()
        };
        let maps = ["pond".to_owned()];
        let packet = pack(&maps, [&places, &changes, &Part::default()]).unwrap();

        let mut rest = &packet[..];
        let mark = rest.split_off(..8).unwrap();
        assert_eq!(mark, [0x8b, 0x4c, 0x59, 0x43, 0x4e, 0x0d, 0x0a, 0x1a]);
        let time = [0xaeb6_62ab, 0x1a2];
        assert_eq!(take::<4>(&mut rest), [time[0], time[1], time[0], time[1]]);
        let [check] = take(&mut rest);
        let mut without = packet.clone();
        without[24..28].fill(0);
        assert_eq!(check, crc32fast::hash(&without));
        let [names, first, second, third] = take(&mut rest);
        assert_eq!((names, take(&mut rest)), (5, [3, 3, 0]));
        assert_eq!(rest.split_off(..5), Some(&b"pond\n"[..]));
        let lists = [first, second, third].map(|size| {
            let packed = rest.split_off(..size as usize).unwrap();
            let mut list = Vec::new();
            DeflateDecoder::new(packed).read_to_end(&mut list).unwrap();
            list
        });
        assert_eq!((take(&mut rest), rest.len()), ([packet.len() as u32], 0));

        let mut list = &lists[0][..];
        assert_eq!(take(&mut list), [5, 7]);
        assert_eq!(list.split_off(..7), Some(&b"me\nyou\n"[..]));
        assert_eq!(take(&mut list), [1]);
        assert_eq!(take(&mut list), time);
        assert_eq!(take(&mut list), [0, 0]);
        // The numbers 3, 0 and 1 are for two people, and have the steps 3, -3 and 1.
        assert_eq!(take(&mut list), [3]);
        let people = list.split_off(..3 * 8).unwrap();
        assert_eq!(people[..6], [3, 0xfd, 1, 0, 0xff, 0]);
        // Both have four numbers of 4 bytes.
        assert_eq!(list.len(), 2 * 4 * 4);
        let mut list = &lists[1][8..];
        assert_eq!(take(&mut list), [u32::MAX, time[0], time[1], 2, 0]);
        assert_eq!(list.len(), 2 * 20);
    }
}
