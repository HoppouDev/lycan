//! Puts numbers that are alike next to each other, so that captures can be packed well.
//!
//! Most people stand still most of the time, so each number is the difference from the last one of the same person.
//! Everything works on bits and never on numbers, so every capture comes back exactly as it was.

use bytemuck::{cast, cast_ref, cast_slice};

use crate::capture::Captures;
use crate::format::{Capture, Entry};
use crate::time::UnixTime;

/// Counts the numbers of an entry without its id.
const NUMBERS: usize = 4;

/// Reads what [`pack`] wrote, piece after piece.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn bytes(&mut self, count: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(count)?;
        self.0 = rest;
        Some(taken)
    }

    fn count(&mut self) -> Option<usize> {
        let bytes = self.bytes(4)?.try_into().ok()?;
        usize::try_from(u32::from_le_bytes(bytes)).ok()
    }

    /// Reads a list of differences, and returns the numbers themselves.
    fn sums(&mut self, count: usize) -> Option<Vec<u64>> {
        let bytes = self.bytes(count.checked_mul(8)?)?;
        let mut last = 0_u64;
        let sums = (0..count).map(|index| {
            let parts = (0..8).map(|part| u64::from(bytes[part * count + index]) << (8 * part));
            last = last.wrapping_add(parts.sum());
            last
        });
        Some(sums.collect())
    }
}

/// Writes the differences of a list of numbers, all of their first bytes first.
fn push_sums(numbers: &(impl Iterator<Item = u64> + Clone), out: &mut Vec<u8>) {
    for part in 0..8 {
        let mut last = 0_u64;
        out.extend(numbers.clone().map(|number| {
            let step = number.wrapping_sub(std::mem::replace(&mut last, number));
            (step >> (8 * part)) as u8
        }));
    }
}

/// Turns small steps in both directions into small numbers.
fn fold(step: u32) -> u32 {
    (step << 1) ^ (step.cast_signed() >> 31).cast_unsigned()
}

/// Returns the step that [`fold`] turned into this.
fn unfold(number: u32) -> u32 {
    (number >> 1) ^ (number & 1).wrapping_neg()
}

/// Returns the numbers that entries have for their players.
fn ids(entries: &[Entry]) -> impl Iterator<Item = u32> {
    let slots: &[[u32; 5]] = cast_slice(entries);
    slots.iter().map(|slot| slot[0])
}

/// Returns the places of all entries, those of each person next to each other.
fn by_player(ids: &[u32]) -> Vec<u32> {
    let mut order: Vec<u32> = (0..ids.len() as u32).collect();
    order.sort_by_key(|place| ids[*place as usize]);
    order
}

/// Writes captures in a way that is easy to pack.
pub(crate) fn pack(captures: &Captures, out: &mut Vec<u8>) {
    let all = || (0..captures.len()).map(|index| captures.get(index));
    out.extend((captures.len() as u32).to_le_bytes());
    push_sums(&all().map(|(capture, _)| capture.time().as_millis()), out);
    push_sums(
        &all().map(|(capture, _)| u32::from(capture.map()).into()),
        out,
    );

    let entries: Vec<[u32; 5]> = all()
        .flat_map(|(_, entries)| entries)
        .map(|entry| *cast_ref(entry))
        .collect();
    // People hardly ever change, so their list is only there when it differs from the one before.
    let mut people: Vec<u32> = Vec::new();
    let mut last: &[Entry] = &[];
    for (_, now) in all() {
        if ids(now).eq(ids(last)) {
            people.push(0);
        } else {
            people.push(now.len() as u32 + 1);
            people.extend(ids(now));
        }
        last = now;
    }
    out.extend((people.len() as u32).to_le_bytes());
    push_sums(&people.iter().map(|number| (*number).into()), out);

    let ids: Vec<u32> = entries.iter().map(|entry| entry[0]).collect();
    let order = by_player(&ids);
    for number in 1..=NUMBERS {
        let mut last = (None, 0);
        let steps: Vec<u32> = order
            .iter()
            .map(|place| {
                let entry = entries[*place as usize];
                let (player, before) =
                    std::mem::replace(&mut last, (Some(entry[0]), entry[number]));
                let before = if player == Some(entry[0]) { before } else { 0 };
                fold(entry[number].wrapping_sub(before))
            })
            .collect();
        for part in 0..4 {
            out.extend(steps.iter().map(|step| (step >> (8 * part)) as u8));
        }
    }
}

/// Reads captures that [`pack`] wrote into as many slots, or returns nothing if they don't fit.
pub(crate) fn unpack(bytes: &[u8], slots: &mut [Entry]) -> Option<()> {
    let mut reader = Reader(bytes);
    let count = reader.count()?;
    let times = reader.sums(count)?;
    let maps = reader.sums(count)?;
    let people = reader.count()?;
    let people = reader.sums(people)?;

    // Each slot of an entry gets its id first, and the places of all entries are kept.
    let mut people = people.into_iter();
    let mut places = Vec::with_capacity(slots.len());
    let mut ids = Vec::with_capacity(slots.len());
    let mut at = 0;
    let mut last = 0..0;
    for (time, map) in times.into_iter().zip(maps) {
        let start = ids.len();
        match people.next()? {
            0 => ids.extend_from_within(last),
            more => {
                for _ in 1..more {
                    ids.push(u32::try_from(people.next()?).ok()?);
                }
            }
        }
        last = start..ids.len();
        let own = slots.get_mut(at..at + 1 + last.len())?;
        let map = u32::try_from(map).ok()?;
        let capture = Capture::new(UnixTime::from_millis(time), map.into(), last.len() as u32);
        own[0] = cast(capture);
        places.extend(at + 1..at + 1 + last.len());
        at += own.len();
    }
    if at != slots.len() {
        return None;
    }

    let order = by_player(&ids);
    let count = order.len();
    let bytes = reader.bytes(count.checked_mul(4 * NUMBERS)?)?;
    let mut entries: Vec<[u32; 5]> = ids.iter().map(|id| [*id, 0, 0, 0, 0]).collect();
    for (number, bytes) in (1..=NUMBERS).zip(bytes.chunks_exact((4 * count).max(1))) {
        let mut last = (None, 0_u32);
        for (index, place) in order.iter().enumerate() {
            let entry = &mut entries[*place as usize];
            let parts = (0..4).map(|part| u32::from(bytes[part * count + index]) << (8 * part));
            let before = if last.0 == Some(entry[0]) { last.1 } else { 0 };
            entry[number] = before.wrapping_add(unfold(parts.sum()));
            last = (Some(entry[0]), entry[number]);
        }
    }
    for (place, entry) in places.into_iter().zip(entries) {
        slots[place] = cast(entry);
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use bytemuck::allocation::zeroed_vec;

    use super::*;
    use crate::samples::wild;

    #[test]
    fn captures_come_back_bit_for_bit() {
        for count in [0, 1, 2, 100] {
            let captures = wild(count);
            let mut bytes = Vec::new();
            pack(&captures, &mut bytes);
            let mut slots: Vec<Entry> = zeroed_vec(captures.as_bytes().len() / 20);
            unpack(&bytes, &mut slots).unwrap();
            let found: &[u8] = bytemuck::cast_slice(&slots);
            assert!(found == captures.as_bytes(), "{count} captures differ");
        }
    }

    #[test]
    fn broken_bytes_are_no_captures_and_no_panic() {
        let captures = wild(8);
        let mut bytes = Vec::new();
        pack(&captures, &mut bytes);
        let count = captures.as_bytes().len() / 20;
        let mut slots: Vec<Entry> = zeroed_vec(count);
        for cut in 0..bytes.len() {
            assert!(unpack(&bytes[..cut], &mut slots).is_none());
        }
        assert!(unpack(&bytes, &mut slots[1..]).is_none());
        for index in 0..bytes.len() {
            let mut broken = bytes.clone();
            broken[index] ^= 0xff;
            // Some of these are other captures, but none may end the program.
            let _ = unpack(&broken, &mut slots);
        }
    }

    #[test]
    fn steps_in_both_directions_are_small() {
        for step in [0, 1, -1, 300, -300, i32::MIN, i32::MAX] {
            assert_eq!(unfold(fold(step.cast_unsigned())), step.cast_unsigned());
        }
        assert_eq!(
            [0, -1, 1].map(|step: i32| fold(step.cast_unsigned())),
            [0, 1, 2]
        );
    }
}
