//! Carries what the hooks notice in the game to this program, which reads it like any other memory of the game.

use std::array;
use std::sync::atomic::{AtomicU64, Ordering, fence};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use mat::{Addr, Memory, Process};

/// Are the signals that the hooks pass on, and which the game resets by itself.
pub const SIGNALS: [&str; 11] = [
    ACTION,
    "action_add_tail_shake",
    "action_camera_take",
    "action_dip",
    "action_flap",
    "action_flip",
    "action_input_1",
    "do_item_action",
    PRESSED,
    "jump",
    "land",
];
/// Is the only signal that has a value of its own.
pub const ACTION: &str = "action";
/// Is what [`ACTION`] is while nobody does anything.
pub const NO_ACTION: &str = "NONE";
/// Is the signal for a note.
pub const PRESSED: &str = "fish_input_pressed";
/// Is the direction of the next note, which stays until another one comes.
pub const DIRECTION: &str = "fish_input_type";

/// Is enough for several seconds of a full server, while the recorder looks 20 times in one.
const SLOTS: usize = 4096;
/// Counts the numbers in a slot, which are its own number, the time, the kind, the id and the text.
const WORDS: usize = 16;
/// Is where the text of a slot starts.
const TEXT: usize = 5;
/// Counts the bytes of a number.
const WORD: usize = size_of::<u64>();
/// Is where the slots start, behind the count and the mark.
const START: u64 = 2 * WORD as u64;

/// Tells what an event is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u64)]
pub enum Kind {
    /// Means that a model got a value, with its id and with the value behind the name.
    Signal = 0,
    /// Means that a method was called over the network, with the id of the caller or zeros for this computer.
    Call = 1,
}

/// Has the last events, in memory that another program can read at any time.
///
/// The name under which the hooks export it has a number, which has to change with this layout.
#[derive(Debug)]
#[repr(C)]
pub struct Ring {
    /// Counts all events so far.
    next: AtomicU64,
    /// Is 1 once no event can be missing.
    is_complete: AtomicU64,
    slots: [[AtomicU64; WORDS]; SLOTS],
}

impl Ring {
    /// Creates a ring without events.
    pub const fn new() -> Self {
        Ring {
            next: AtomicU64::new(0),
            is_complete: AtomicU64::new(0),
            slots: [const { [const { AtomicU64::new(0) }; WORDS] }; SLOTS],
        }
    }

    /// Tells that no event is missing from now on.
    pub fn complete(&self) {
        self.is_complete.store(1, Ordering::Release);
    }

    /// Adds an event that happens right now, whose UTF-16 text is cut off after 88 characters.
    pub fn push(&self, kind: Kind, id: [u8; 16], text: impl IntoIterator<Item = u16>) {
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let index = self.next.fetch_add(1, Ordering::Relaxed);
        let slot = &self.slots[index as usize % SLOTS];
        // A reader waits for the number, so that it never takes a half written event.
        slot[0].store(0, Ordering::Relaxed);
        fence(Ordering::Release);
        let id = u128::from_le_bytes(id);
        slot[1].store(
            now.unwrap_or_default().as_millis() as u64,
            Ordering::Relaxed,
        );
        slot[2].store(kind as u64, Ordering::Relaxed);
        slot[3].store(id as u64, Ordering::Relaxed);
        slot[4].store((id >> 64) as u64, Ordering::Relaxed);
        let mut text = text
            .into_iter()
            .map(|unit| u8::try_from(unit).ok().filter(u8::is_ascii).unwrap_or(b'?'));
        for word in &slot[TEXT..] {
            let bytes: [u8; WORD] = array::from_fn(|_| text.next().unwrap_or(0));
            word.store(u64::from_le_bytes(bytes), Ordering::Relaxed);
        }
        slot[0].store(index + 1, Ordering::Release);
    }
}

impl Default for Ring {
    fn default() -> Self {
        Self::new()
    }
}

/// Is something that a hook noticed.
#[derive(Debug)]
pub struct Event {
    /// Is what it is about.
    pub kind: Kind,
    /// Belongs to the model or the caller.
    pub id: [u8; 16],
    /// Is a signal with its value behind a space, or a class and its method with a dot between them.
    pub text: String,
    /// Is when it happened.
    pub at: Instant,
}

/// Follows the ring in the game.
#[derive(Debug)]
pub struct Reader {
    at: Addr,
    /// Counts the events that were read or skipped, once there was a first look.
    seen: Option<u64>,
}

impl Reader {
    /// Creates a reader for the ring at an address, which starts with the events after its first look.
    pub fn new(at: Addr) -> Self {
        Reader { at, seen: None }
    }

    /// Skips everything until the next look.
    pub fn skip(&mut self) {
        self.seen = None;
    }

    /// Returns whether no event is missing.
    ///
    /// # Errors
    ///
    /// Fails when the game can't be read.
    pub fn is_complete(&self, sbox: &Process) -> mat::Result<bool> {
        let is_complete: u64 = sbox.read(self.at + WORD as u64)?;
        Ok(is_complete != 0)
    }

    /// Returns the events since the last look.
    ///
    /// # Errors
    ///
    /// Fails when the game can't be read.
    pub fn read(&mut self, sbox: &Process) -> mat::Result<Vec<Event>> {
        let next: u64 = sbox.read(self.at)?;
        // Whatever is older than the ring was overwritten.
        let oldest = next.saturating_sub(SLOTS as u64);
        let seen = self.seen.get_or_insert(next);
        *seen = (*seen).max(oldest);
        let (now, clock) = (Instant::now(), SystemTime::now());
        let clock = clock.duration_since(UNIX_EPOCH).unwrap_or_default();
        let mut events = Vec::new();
        while *seen < next {
            let place = *seen % SLOTS as u64;
            let at = self.at + START + place * (WORDS * WORD) as u64;
            let slot: [u64; WORDS] = sbox.read(at)?;
            let number: u64 = sbox.read(at)?;
            if slot[0] <= *seen {
                // It is still being written, and comes with the next look.
                break;
            }
            *seen += 1;
            // A newer event can have replaced it meanwhile.
            if slot[0] == *seen && number == *seen {
                let ago = clock.saturating_sub(Duration::from_millis(slot[1]));
                events.extend(event(&slot, now.checked_sub(ago).unwrap_or(now)));
            }
        }
        Ok(events)
    }
}

/// Returns the event in a slot, unless a hook of another version wrote it.
fn event(slot: &[u64; WORDS], at: Instant) -> Option<Event> {
    let kind = [Kind::Signal, Kind::Call]
        .into_iter()
        .find(|kind| *kind as u64 == slot[2])?;
    let id = u128::from(slot[3]) | u128::from(slot[4]) << 64;
    let text = slot[TEXT..].iter().flat_map(|word| word.to_le_bytes());
    let text = text.take_while(|byte| *byte != 0).map(char::from);
    Some(Event {
        kind,
        id: id.to_le_bytes(),
        text: text.collect(),
        at,
    })
}

#[cfg(test)]
mod tests {
    use mat::Pid;

    use super::*;

    /// Returns this program, and a reader that already had its first look at the ring.
    fn open(ring: &Ring) -> (Process, Reader) {
        let own = Process::open(Pid::current().unwrap()).unwrap();
        let mut reader = Reader::new(Addr::new(std::ptr::from_ref(ring).addr() as u64));
        assert!(reader.read(&own).unwrap().is_empty());
        (own, reader)
    }

    fn texts(reader: &mut Reader, own: &Process) -> Vec<String> {
        let events = reader.read(own).unwrap();
        events.into_iter().map(|event| event.text).collect()
    }

    #[test]
    fn events_arrive_once_and_as_they_were() {
        static RING: Ring = Ring::new();
        RING.push(Kind::Call, [1; 16], "before".encode_utf16());
        let (own, mut reader) = open(&RING);
        assert!(!reader.is_complete(&own).unwrap());
        RING.complete();
        assert!(reader.is_complete(&own).unwrap());

        let id = array::from_fn(|place| place as u8);
        RING.push(Kind::Signal, id, "action WAVE".encode_utf16());
        RING.push(Kind::Call, [0; 16], "é".repeat(100).encode_utf16());
        let events = reader.read(&own).unwrap();
        let [signal, call] = events.as_slice() else {
            panic!("{events:?}");
        };
        assert_eq!((signal.kind, signal.id), (Kind::Signal, id));
        assert_eq!(signal.text, "action WAVE");
        assert!(signal.at.elapsed() < Duration::from_secs(5));
        assert_eq!(
            (call.kind, call.text.as_str()),
            (Kind::Call, "?".repeat(88).as_str())
        );
        assert!(reader.read(&own).unwrap().is_empty());
    }

    #[test]
    fn only_overwritten_events_are_lost() {
        static RING: Ring = Ring::new();
        let (own, mut reader) = open(&RING);
        let count = SLOTS + 10;
        for number in 0..count {
            RING.push(Kind::Call, [0; 16], number.to_string().encode_utf16());
        }
        let expected: Vec<_> = (10..count).map(|number| number.to_string()).collect();
        assert_eq!(texts(&mut reader, &own), expected);
    }

    #[test]
    fn a_half_written_event_comes_later() {
        static RING: Ring = Ring::new();
        let (own, mut reader) = open(&RING);
        for text in ["one", "two", "three"] {
            RING.push(Kind::Call, [0; 16], text.encode_utf16());
        }
        let number = RING.slots[1][0].swap(0, Ordering::Relaxed);
        assert_eq!(texts(&mut reader, &own), ["one"]);
        RING.slots[1][0].store(number, Ordering::Relaxed);
        assert_eq!(texts(&mut reader, &own), ["two", "three"]);
    }
}
