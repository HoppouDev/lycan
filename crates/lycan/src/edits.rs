//! Hands changes of objects to the hooks, which make them in the running game.
//!
//! This program never writes to the memory of the game.
//! The hooks open a socket that only the user can reach, and look into it once per frame.
//! They undo everything once the connection ends, so nothing stays when this program closes or crashes.

use std::collections::{HashMap, VecDeque};
use std::io::{self, ErrorKind, Read, Write};
use std::net::Shutdown;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::{env, fs, process};

/// Is how many numbers a place has.
const NUMBERS: usize = 10;
/// Is how long a value is, which are its kind and its numbers.
const VALUE: usize = 1 + NUMBERS * size_of::<f32>();
/// Is how long an edit is, which are an id, the new value and the old one.
const EDIT: usize = 16 + 2 * VALUE;
/// Is how long the name of a scene can be, which comes before all edits.
const SCENE: usize = 64;
/// Is how much is read in a frame, which is more than all objects of a map need.
const CHUNK: usize = 1 << 16;
/// Is what the game answers to the only sender that it listens to.
const WELCOME: [u8; 1] = [1];

/// Is where an object is in the one that it belongs to, in inches with z up.
///
/// Unlike a place on the map, it stays the same whatever happens to the other one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    /// Has x, y and z.
    pub position: [f32; 3],
    /// Has the size on each axis.
    pub scale: [f32; 3],
    /// Is a quaternion as x, y, z and w.
    pub turn: [f32; 4],
}

/// Is a value of an object or a component.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value {
    /// Says where an object is.
    At(Place),
    /// Says whether a component does anything.
    Enabled(bool),
}

/// Changes a value in the running game.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Edit {
    /// Belongs to the object or the component, as it lies in memory.
    pub id: [u8; 16],
    /// Is what it should be.
    pub now: Value,
    /// Is what the map has, and what comes back in the end.
    pub before: Value,
}

impl Place {
    fn numbers(&self) -> [f32; NUMBERS] {
        let [x, y, z] = self.position;
        let [a, b, c] = self.scale;
        let [i, j, k, w] = self.turn;
        [x, y, z, a, b, c, i, j, k, w]
    }

    /// Returns a place unless the engine would refuse its numbers.
    fn read(numbers: [f32; NUMBERS]) -> Option<Self> {
        let [x, y, z, a, b, c, i, j, k, w] = numbers;
        let turn = [i, j, k, w];
        let length: f32 = turn.iter().map(|part| part * part).sum();
        let is_fine = numbers.iter().all(|number| number.is_finite());
        (is_fine && (0.9..1.1).contains(&length)).then_some(Place {
            position: [x, y, z],
            scale: [a, b, c],
            turn,
        })
    }
}

impl Value {
    fn write(&self, to: &mut Vec<u8>) {
        let (kind, numbers) = match self {
            Value::At(place) => (0, place.numbers()),
            Value::Enabled(is_enabled) => (1 + u8::from(*is_enabled), [0.0; NUMBERS]),
        };
        to.push(kind);
        to.extend(numbers.iter().flat_map(|number| number.to_le_bytes()));
    }

    fn read(bytes: &[u8]) -> Option<Self> {
        let (kind, bytes) = bytes.split_first()?;
        let (parts, _) = bytes.as_chunks();
        let mut numbers = [0.0; NUMBERS];
        for (number, part) in numbers.iter_mut().zip(parts) {
            *number = f32::from_le_bytes(*part);
        }
        match kind {
            0 => Place::read(numbers).map(Value::At),
            1 | 2 => Some(Value::Enabled(*kind == 2)),
            _ => None,
        }
    }

    fn is_place(&self) -> bool {
        !matches!(self, Value::Enabled(_))
    }
}

impl Edit {
    fn write(&self, to: &mut Vec<u8>) {
        to.extend(self.id);
        self.now.write(to);
        self.before.write(to);
    }

    fn read(bytes: &[u8]) -> Option<Self> {
        let (id, values) = bytes.split_first_chunk()?;
        let (now, before) = values.split_at_checked(VALUE)?;
        let (now, before) = (Value::read(now)?, Value::read(before)?);
        // Otherwise the old value could not undo the new one.
        (now.is_place() == before.is_place()).then_some(Edit {
            id: *id,
            now,
            before,
        })
    }
}

/// Returns where the socket of a game is, as that game sees it.
///
/// The number changes with everything that goes through it.
fn socket(game: u32) -> Option<PathBuf> {
    let folder = PathBuf::from(env::var_os("XDG_RUNTIME_DIR")?);
    Some(folder.join(format!("lycan-edits-2-{game}.sock")))
}

/// Sends edits to a running game.
///
/// The game undoes all of them once this is dropped.
#[derive(Debug)]
pub struct Sender {
    stream: UnixStream,
    /// Is what the game had no room for yet.
    waiting: Vec<u8>,
    is_welcome: bool,
}

impl Sender {
    /// Connects to the hooks in a game, for the scene with this name.
    ///
    /// # Errors
    ///
    /// Fails when the game has no hooks, or some of another version.
    pub fn open(game: u32, scene: &str) -> io::Result<Self> {
        let path = socket(game).ok_or(ErrorKind::NotFound)?;
        // Steam gives the game folders of its own, which this leads to.
        let root = PathBuf::from(format!("/proc/{game}/root"));
        let path = root.join(path.strip_prefix("/").unwrap_or(&path));
        Sender::new(UnixStream::connect(path)?, scene)
    }

    fn new(stream: UnixStream, scene: &str) -> io::Result<Self> {
        stream.set_nonblocking(true)?;
        let mut waiting = scene.as_bytes().to_vec();
        waiting.resize(SCENE, 0);
        Ok(Sender {
            stream,
            waiting,
            is_welcome: false,
        })
    }

    /// Adds an edit, which leaves with the next [`flush`](Sender::flush).
    pub fn push(&mut self, edit: &Edit) {
        edit.write(&mut self.waiting);
    }

    /// Sends as much as the game has room for, without waiting for it.
    ///
    /// # Errors
    ///
    /// Fails when the game closed, or takes no edits any more.
    pub fn flush(&mut self) -> io::Result<()> {
        // The game only sends its answer, so later this finds out whether it is still there.
        match self.stream.read(&mut [0; WELCOME.len()]) {
            Ok(0) => return Err(ErrorKind::BrokenPipe.into()),
            Ok(_) => self.is_welcome = true,
            Err(e) if !matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {
                return Err(e);
            }
            _ => {}
        }
        while !self.waiting.is_empty() {
            match self.stream.write(&self.waiting) {
                Ok(count) => drop(self.waiting.drain(..count)),
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    /// Returns whether the game answered that it takes the edits, and not those of another sender.
    pub fn is_welcome(&self) -> bool {
        self.is_welcome
    }

    /// Returns whether the game still has to take something.
    pub fn is_busy(&self) -> bool {
        !self.waiting.is_empty()
    }
}

impl Drop for Sender {
    fn drop(&mut self) {
        close(&self.stream);
    }
}

/// Ends a connection at once, although a process that starts right now can have a copy of it.
fn close(stream: &UnixStream) {
    // It only fails when the other side was faster.
    let _ = stream.shutdown(Shutdown::Both);
}

/// Tells a sender that the game listens to it.
fn welcome(mut stream: &UnixStream) -> io::Result<()> {
    stream.set_nonblocking(true)?;
    stream.write_all(&WELCOME)
}

/// Takes edits in the running game, and knows how to undo them.
#[derive(Debug)]
pub struct Inbox {
    listener: UnixListener,
    stream: Option<UnixStream>,
    /// Is what came without its end yet.
    bytes: Vec<u8>,
    /// Is the name of the scene that the edits are for.
    scene: Vec<u8>,
    /// Has the last value for each place, and then for each component.
    waiting: [VecDeque<([u8; 16], Value)>; 2],
    /// Has what the map has for everything that was changed.
    before: HashMap<([u8; 16], bool), Value>,
}

impl Inbox {
    /// Opens the socket of this process, which is the game.
    ///
    /// # Errors
    ///
    /// Fails when the user has no folder for it.
    pub fn open() -> io::Result<Self> {
        let path = socket(process::id()).ok_or(ErrorKind::NotFound)?;
        // Only an earlier process with the same number can have left one.
        let _ = fs::remove_file(&path);
        Inbox::new(UnixListener::bind(path)?)
    }

    fn new(listener: UnixListener) -> io::Result<Self> {
        listener.set_nonblocking(true)?;
        Ok(Inbox {
            listener,
            stream: None,
            bytes: Vec::new(),
            scene: Vec::new(),
            waiting: Default::default(),
            before: HashMap::new(),
        })
    }

    /// Takes what came since the last frame, and undoes everything once the sender is gone.
    ///
    /// Only one sender can change the game at a time, so all others are closed without an answer.
    pub fn look(&mut self) {
        self.receive_or_undo();
        // Someone new can come in the same frame in which the last one left.
        while let Ok((stream, _)) = self.listener.accept() {
            if self.stream.is_some() || welcome(&stream).is_err() {
                close(&stream);
                continue;
            }
            self.stream = Some(stream);
            self.bytes.clear();
            self.scene.clear();
            self.receive_or_undo();
        }
        self.take();
    }

    fn receive_or_undo(&mut self) {
        if self.receive().is_err() {
            if let Some(stream) = self.stream.take() {
                close(&stream);
            }
            self.undo();
        }
    }

    /// Reads what is there, and fails once nobody sends any more.
    fn receive(&mut self) -> io::Result<()> {
        let Some(stream) = &mut self.stream else {
            return Ok(());
        };
        let start = self.bytes.len();
        self.bytes.resize(start + CHUNK, 0);
        let result = stream.read(&mut self.bytes[start..]);
        self.bytes
            .truncate(start + result.as_ref().copied().unwrap_or_default());
        match result {
            Ok(0) => Err(ErrorKind::UnexpectedEof.into()),
            Err(e) if !matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => Err(e),
            _ => Ok(()),
        }
    }

    /// Puts the edits that are complete in line.
    fn take(&mut self) {
        let bytes = std::mem::take(&mut self.bytes);
        let mut rest = &bytes[..];
        if self.scene.is_empty()
            && let Some((scene, others)) = rest.split_at_checked(SCENE)
        {
            self.scene = scene.to_vec();
            rest = others;
        }
        while !self.scene.is_empty()
            && let Some((edit, others)) = rest.split_at_checked(EDIT)
        {
            rest = others;
            // A broken one can only come from another program, and changes nothing.
            if let Some(edit) = Edit::read(edit) {
                let key = (edit.id, edit.now.is_place());
                self.before.entry(key).or_insert(edit.before);
                self.push(edit.id, edit.now);
            }
        }
        self.bytes = rest.to_vec();
    }

    /// Puts a value in line, or replaces the one that waits for the same.
    fn push(&mut self, id: [u8; 16], value: Value) {
        let line = &mut self.waiting[usize::from(!value.is_place())];
        match line.iter_mut().find(|(other, _)| *other == id) {
            Some((_, waiting)) => *waiting = value,
            None => line.push_back((id, value)),
        }
    }

    /// Brings back what the map has.
    fn undo(&mut self) {
        for ((id, _), before) in std::mem::take(&mut self.before) {
            self.push(id, before);
        }
    }

    /// Returns whether the edits are for the scene with this name.
    pub fn is_for(&self, scene: impl IntoIterator<Item = u16>) -> bool {
        let end = self.scene.iter().position(|byte| *byte == 0);
        let name = String::from_utf8_lossy(&self.scene[..end.unwrap_or(self.scene.len())]);
        !name.is_empty() && name.encode_utf16().eq(scene)
    }

    /// Returns the next object with its new place.
    pub fn next_place(&mut self) -> Option<([u8; 16], Place)> {
        match self.waiting[0].pop_front()? {
            (id, Value::At(place)) => Some((id, place)),
            _ => None,
        }
    }

    /// Returns the next component, and whether it should do anything.
    pub fn next_switch(&mut self) -> Option<([u8; 16], bool)> {
        match self.waiting[1].pop_front()? {
            (id, Value::Enabled(is_enabled)) => Some((id, is_enabled)),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use lycan_map::Map;
    use mat::{Addr, Memory};

    use super::*;
    use crate::game::{entries, find};
    use crate::session::{Session, State};
    use crate::types::connection_info::ConnectionEntry;
    use crate::types::dictionary::Dictionary;
    use crate::types::game_object::GameObject;
    use crate::types::game_transform::GameTransform;

    const HOME: Place = Place {
        position: [1.0, 2.0, 3.0],
        scale: [1.0; 3],
        turn: [0.0, 0.0, 0.0, 1.0],
    };

    fn moved(x: f32) -> Place {
        Place {
            position: [x, 0.0, 0.0],
            ..HOME
        }
    }

    fn shift(id: u8, x: f32) -> Edit {
        Edit {
            id: [id; 16],
            now: Value::At(moved(x)),
            before: Value::At(HOME),
        }
    }

    fn switch(id: u8, is_enabled: bool) -> Edit {
        Edit {
            id: [id; 16],
            now: Value::Enabled(is_enabled),
            before: Value::Enabled(true),
        }
    }

    /// Returns this many senders and the other end, without any folder.
    fn connect_all<const N: usize>(name: &str) -> ([Sender; N], Inbox) {
        let path = env::temp_dir().join(format!("lycan-{name}-{}.sock", process::id()));
        let inbox = Inbox::new(UnixListener::bind(&path).unwrap()).unwrap();
        let senders = [(); N].map(|()| {
            let stream = UnixStream::connect(&path).unwrap();
            Sender::new(stream, "pond").unwrap()
        });
        fs::remove_file(path).unwrap();
        (senders, inbox)
    }

    fn connect(name: &str) -> (Sender, Inbox) {
        let ([sender], inbox) = connect_all(name);
        (sender, inbox)
    }

    fn send(sender: &mut Sender, edits: &[Edit]) {
        for edit in edits {
            sender.push(edit);
        }
        sender.flush().unwrap();
        assert!(!sender.is_busy());
    }

    #[test]
    fn only_the_last_value_of_everything_arrives() {
        let (mut sender, mut inbox) = connect("last");
        send(&mut sender, &[shift(1, 5.0), switch(1, false)]);
        send(&mut sender, &[shift(2, 6.0), shift(1, 7.0)]);
        assert!(!inbox.is_for("pond".encode_utf16()));
        inbox.look();
        assert!(inbox.is_for("pond".encode_utf16()));
        assert!(!inbox.is_for("menu".encode_utf16()));
        assert_eq!(inbox.next_place(), Some(([1; 16], moved(7.0))));
        assert_eq!(inbox.next_place(), Some(([2; 16], moved(6.0))));
        assert_eq!(inbox.next_place(), None);
        assert_eq!(inbox.next_switch(), Some(([1; 16], false)));
        assert_eq!(inbox.next_switch(), None);
    }

    #[test]
    fn everything_comes_back_when_nobody_sends_any_more() {
        let (mut sender, mut inbox) = connect("back");
        send(&mut sender, &[shift(1, 5.0), switch(2, false)]);
        inbox.look();
        assert!(inbox.next_place().is_some() && inbox.next_switch().is_some());
        send(&mut sender, &[shift(1, 6.0)]);
        drop(sender);
        inbox.look();
        inbox.look();
        assert_eq!(inbox.next_place(), Some(([1; 16], HOME)));
        assert_eq!(inbox.next_place(), None);
        assert_eq!(inbox.next_switch(), Some(([2; 16], true)));
        inbox.look();
        assert_eq!((inbox.next_place(), inbox.next_switch()), (None, None));
    }

    #[test]
    fn only_one_sender_at_a_time_is_welcome() {
        let ([mut first, mut second], mut inbox) = connect_all("two");
        send(&mut first, &[shift(1, 5.0)]);
        send(&mut second, &[shift(2, 6.0)]);
        assert!(!first.is_welcome() && !second.is_welcome());
        inbox.look();
        first.flush().unwrap();
        assert!(second.flush().is_err());
        assert!(first.is_welcome() && !second.is_welcome());
        assert_eq!(inbox.next_place(), Some(([1; 16], moved(5.0))));
        assert_eq!(inbox.next_place(), None);
    }

    #[test]
    fn a_late_or_broken_edit_does_no_harm() {
        let (mut sender, mut inbox) = connect("broken");
        send(&mut sender, &[]);
        let mut bytes = Vec::new();
        shift(1, f32::NAN).write(&mut bytes);
        let mut mixed = shift(1, 5.0);
        mixed.before = Value::Enabled(true);
        mixed.write(&mut bytes);
        shift(3, 5.0).write(&mut bytes);
        let (first, second) = bytes.split_at(bytes.len() - 7);
        sender.waiting.extend(first);
        sender.flush().unwrap();
        inbox.look();
        assert_eq!(inbox.next_place(), None);
        sender.waiting.extend(second);
        sender.flush().unwrap();
        inbox.look();
        assert_eq!(inbox.next_place(), Some(([3; 16], moved(5.0))));
        assert_eq!(inbox.next_place(), None);
    }

    #[test]
    #[ignore = "needs the files of the game, and s&box running with a player in Mouse Fishing"]
    fn objects_have_the_ids_of_the_running_game() {
        let mut session = Session::find().unwrap();
        let samples = (0..50).find_map(|_| match session.players().unwrap() {
            State::Playing(samples) => Some(samples),
            _ => None,
        });
        let samples = samples.expect("the player should have spawned");
        let map = Map::open(&samples[0].scene).unwrap().unwrap();
        let (_, look) = session.look(&samples);
        let all = |name: &str| -> HashMap<[u8; 16], Addr> {
            let path = format!(
                "[package.pom.mouse_fishing!Sandbox.Movement.MousePlayer.localInstance.GameObject.Scene.Directory.{name}]"
            );
            let at = find(look.sbox, &look.objects.map, &path).unwrap();
            let all: Dictionary = look.sbox.read(at).unwrap();
            // Its entries look the same for all values that are references.
            let all: Vec<ConnectionEntry> = entries(look.sbox, all.entries, all.count).unwrap();
            let all = all.iter().filter(|entry| !entry.value.is_null());
            all.map(|entry| (entry.key.0, entry.value.into())).collect()
        };
        let (objects, components) = (all("objectsById"), all("componentsById"));
        let (mut known, mut missing, mut elsewhere) = (0, Vec::new(), Vec::new());
        for object in &map.objects {
            // The game has no pieces of a landscape that is whole.
            let ids = object.ids.as_ref().filter(|ids| ids.landscape.is_none());
            let Some(ids) = ids else { continue };
            known += 1;
            let mut parts = ids.models.iter().chain(&ids.colliders);
            let Some(at) = objects.get(&ids.object) else {
                missing.push(&object.name);
                continue;
            };
            if !parts.all(|id| components.contains_key(id)) {
                missing.push(&object.name);
            }
            let there: GameObject = look.sbox.read(*at).unwrap();
            let there: GameTransform = look.sbox.read(there.game_transform).unwrap();
            let there = there.target_local;
            let (scale, _, place) = ids.local.to_scale_rotation_translation();
            let is_there = there.position.abs_diff_eq(place, 0.1);
            if !is_there || !there.scale.abs_diff_eq(scale, 0.01) {
                elsewhere.push(&object.name);
            }
        }
        println!("{known} known, missing {missing:?}, elsewhere {elsewhere:?}");
        assert!(known > 100 && missing.is_empty() && elsewhere.len() * 10 < known);
    }
}
