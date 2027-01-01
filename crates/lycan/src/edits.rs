//! Hands changes of objects and new ones to the hooks, which make them in the running game.
//!
//! This program never writes to the memory of the game.
//! The hooks open a socket that only the user can reach, and look into it once per frame.
//! They undo everything once the connection ends, so nothing stays when this program closes or crashes.

use std::char::REPLACEMENT_CHARACTER;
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
/// Is how many bytes the name of a scene has before all messages, which a longer one does not fit into.
const SCENE: usize = 64;
/// Starts a message with an edit.
const EDIT: u8 = 0;
/// Starts a message with a new object.
const OBJECT: u8 = 1;
/// Is how long a message can be, which is far more than any piece of a landscape needs.
const LONGEST: usize = 1 << 24;
/// Is how much is read at once.
const CHUNK: usize = 1 << 16;
/// Is how often this happens in a frame, which is enough for all that a socket holds.
const CHUNKS: usize = 4;
/// Is what the game answers to the only sender that it listens to, and for each new object.
const ANSWER: [u8; 1] = [1];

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
    /// Says that a component does nothing, although whoever joins gets it as one that does.
    ///
    /// It only comes back when the connection ends.
    Resting,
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

/// Is an object that the running game does not have yet, with everything in it.
#[derive(Clone, Debug, PartialEq)]
pub struct NewObject {
    /// Belongs to the object that it gets into.
    pub parent: [u8; 16],
    /// Is its own id, which has to be in its description as well.
    pub id: [u8; 16],
    /// Is the name of the model that it needs.
    pub name: String,
    /// Is the file of this model, in the form of those that the game compiles.
    pub model: Vec<u8>,
    /// Describes it like a scene of the game.
    pub json: String,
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
            Value::Resting => (3, [0.0; NUMBERS]),
        };
        to.push(kind);
        to.extend(numbers.iter().flat_map(|number| number.to_le_bytes()));
    }

    fn read(bytes: &[u8; VALUE]) -> Option<Self> {
        let (kind, bytes) = bytes.split_first()?;
        let (parts, _) = bytes.as_chunks();
        let mut numbers = [0.0; NUMBERS];
        for (number, part) in numbers.iter_mut().zip(parts) {
            *number = f32::from_le_bytes(*part);
        }
        match kind {
            0 => Place::read(numbers).map(Value::At),
            1 | 2 => Some(Value::Enabled(*kind == 2)),
            3 => Some(Value::Resting),
            _ => None,
        }
    }

    fn is_place(&self) -> bool {
        matches!(self, Value::At(_))
    }
}

impl Edit {
    fn write(&self) -> Vec<u8> {
        let mut bytes = self.id.to_vec();
        self.now.write(&mut bytes);
        self.before.write(&mut bytes);
        bytes
    }

    fn read(bytes: &[u8]) -> Option<Self> {
        let (id, values) = bytes.split_first_chunk()?;
        let (now, before) = values.split_first_chunk()?;
        let (now, before) = (Value::read(now)?, Value::read(before.try_into().ok()?)?);
        // Otherwise the old value could not undo the new one.
        (now.is_place() == before.is_place()).then_some(Edit {
            id: *id,
            now,
            before,
        })
    }
}

impl NewObject {
    fn write(&self) -> Vec<u8> {
        let mut bytes = [self.parent, self.id].concat();
        for part in [self.name.as_bytes(), &self.model] {
            bytes.extend((part.len() as u32).to_le_bytes());
            bytes.extend(part);
        }
        bytes.extend(self.json.as_bytes());
        bytes
    }

    fn read(bytes: &[u8]) -> Option<Self> {
        fn part(bytes: &[u8]) -> Option<(&[u8], &[u8])> {
            let (length, bytes) = bytes.split_first_chunk()?;
            bytes.split_at_checked(u32::from_le_bytes(*length) as usize)
        }
        let text = |bytes: &[u8]| String::from_utf8(bytes.to_vec()).ok();
        let (parent, bytes) = bytes.split_first_chunk()?;
        let (id, bytes) = bytes.split_first_chunk()?;
        let (name, bytes) = part(bytes)?;
        let (model, json) = part(bytes)?;
        Some(NewObject {
            parent: *parent,
            id: *id,
            name: text(name)?,
            model: model.to_vec(),
            json: text(json)?,
        })
    }
}

/// Returns where the socket of a game is, as that game sees it.
///
/// The number changes with everything that goes through it.
fn socket(game: u32) -> Option<PathBuf> {
    let folder = PathBuf::from(env::var_os("XDG_RUNTIME_DIR")?);
    Some(folder.join(format!("lycan-edits-3-{game}.sock")))
}

/// Sends edits and new objects to a running game.
///
/// The game undoes all of them once this is dropped.
#[derive(Debug)]
pub struct Sender {
    stream: UnixStream,
    /// Is what the game had no room for yet.
    waiting: VecDeque<u8>,
    is_welcome: bool,
    /// Is how many new objects the game does not have yet.
    missing: usize,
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
            waiting: waiting.into(),
            is_welcome: false,
            missing: 0,
        })
    }

    /// Adds an edit, which leaves with the next [`flush`](Sender::flush).
    pub fn push(&mut self, edit: &Edit) {
        self.add(EDIT, &edit.write());
    }

    /// Adds a new object, which leaves with the next [`flush`](Sender::flush).
    ///
    /// The game makes no edit before it has all new objects.
    pub fn create(&mut self, object: &NewObject) {
        self.missing += 1;
        self.add(OBJECT, &object.write());
    }

    fn add(&mut self, kind: u8, message: &[u8]) {
        self.waiting.push_back(kind);
        self.waiting.extend((message.len() as u32).to_le_bytes());
        self.waiting.extend(message);
    }

    /// Sends as much as the game has room for, without waiting for it.
    ///
    /// # Errors
    ///
    /// Fails when the game closed, or takes no edits any more.
    pub fn flush(&mut self) -> io::Result<()> {
        // The game only sends its answers, so this also finds out whether it is still there.
        match self.stream.read(&mut [0; 256]) {
            Ok(0) => return Err(ErrorKind::BrokenPipe.into()),
            Ok(count) => {
                let made = count - usize::from(!self.is_welcome);
                self.missing = self.missing.saturating_sub(made);
                self.is_welcome = true;
            }
            Err(e) if !matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {
                return Err(e);
            }
            _ => {}
        }
        while !self.waiting.is_empty() {
            match self.stream.write(self.waiting.as_slices().0) {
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

    /// Returns whether the game still has to take something, or to make a new object.
    pub fn is_busy(&self) -> bool {
        !self.waiting.is_empty() || self.missing > 0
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
    stream.write_all(&ANSWER)
}

/// Takes edits and new objects in the running game, and knows how to undo them.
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
    /// Are all components that rest.
    resting: Vec<[u8; 16]>,
    /// Are the new objects that the game does not have yet.
    objects: VecDeque<NewObject>,
    /// Are those that it has.
    made: Vec<[u8; 16]>,
    /// Are those of the last sender, which have to go.
    useless: VecDeque<[u8; 16]>,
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
            resting: Vec::new(),
            objects: VecDeque::new(),
            made: Vec::new(),
            useless: VecDeque::new(),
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
            self.scene.clear();
            self.receive_or_undo();
        }
    }

    fn receive_or_undo(&mut self) {
        if self.receive().and_then(|()| self.take()).is_err() {
            if let Some(stream) = self.stream.take() {
                close(&stream);
            }
            self.bytes.clear();
            self.undo();
        }
    }

    /// Reads what is there, and fails once nobody sends any more.
    fn receive(&mut self) -> io::Result<()> {
        let Some(stream) = &mut self.stream else {
            return Ok(());
        };
        for _ in 0..CHUNKS {
            let start = self.bytes.len();
            self.bytes.resize(start + CHUNK, 0);
            let result = stream.read(&mut self.bytes[start..]);
            self.bytes
                .truncate(start + result.as_ref().copied().unwrap_or_default());
            match result {
                Ok(0) => return Err(ErrorKind::UnexpectedEof.into()),
                Ok(CHUNK) => {}
                Err(e) if !matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {
                    return Err(e);
                }
                _ => break,
            }
        }
        Ok(())
    }

    /// Puts everything that is complete in line, and fails when something never can be.
    fn take(&mut self) -> io::Result<()> {
        let bytes = std::mem::take(&mut self.bytes);
        let mut rest = &bytes[..];
        if self.scene.is_empty()
            && let Some((scene, others)) = rest.split_at_checked(SCENE)
        {
            self.scene = scene.to_vec();
            rest = others;
        }
        // The new objects can have the ids of those that still have to go.
        while !self.scene.is_empty()
            && self.useless.is_empty()
            && let Some((&[kind, ref length @ ..], others)) = rest.split_first_chunk::<5>()
        {
            let length = u32::from_le_bytes(*length) as usize;
            if length > LONGEST {
                return Err(ErrorKind::InvalidData.into());
            }
            let Some((message, others)) = others.split_at_checked(length) else {
                break;
            };
            rest = others;
            // A broken one can only come from another program, and changes nothing.
            match kind {
                EDIT => {
                    if let Some(edit) = Edit::read(message) {
                        self.edit(&edit);
                    }
                }
                OBJECT => self.objects.extend(NewObject::read(message)),
                _ => {}
            }
        }
        let done = bytes.len() - rest.len();
        self.bytes = bytes;
        self.bytes.drain(..done);
        Ok(())
    }

    fn edit(&mut self, edit: &Edit) {
        let key = (edit.id, edit.now.is_place());
        self.before.entry(key).or_insert(edit.before);
        if edit.now == Value::Resting && !self.resting.contains(&edit.id) {
            self.resting.push(edit.id);
        }
        self.push(edit.id, edit.now);
    }

    /// Puts a value in line, or replaces the one that waits for the same.
    fn push(&mut self, id: [u8; 16], value: Value) {
        let line = &mut self.waiting[usize::from(!value.is_place())];
        match line.iter_mut().find(|(other, _)| *other == id) {
            Some((_, waiting)) => *waiting = value,
            None => line.push_back((id, value)),
        }
    }

    /// Brings back what the map has, and then takes away what it does not have.
    fn undo(&mut self) {
        for ((id, _), before) in std::mem::take(&mut self.before) {
            self.push(id, before);
        }
        // The engine only brings a component back when it notices a change.
        let both = [false, true].map(Value::Enabled);
        let resting = self.resting.drain(..);
        self.waiting[1].extend(resting.flat_map(|id| both.map(|value| (id, value))));
        self.objects.clear();
        self.useless.extend(self.made.drain(..));
    }

    /// Returns whether the edits are for the scene with this name.
    pub fn is_for(&self, scene: impl IntoIterator<Item = u16>) -> bool {
        let end = self.scene.iter().position(|byte| *byte == 0);
        let name = &self.scene[..end.unwrap_or(self.scene.len())];
        let scene = char::decode_utf16(scene).map(|part| part.unwrap_or(REPLACEMENT_CHARACTER));
        let scene: String = scene.collect();
        // The sender cuts off the end of a long one.
        let start = scene.as_bytes().get(..SCENE).unwrap_or(scene.as_bytes());
        !name.is_empty() && name == start
    }

    /// Returns the next object with its new place.
    pub fn next_place(&mut self) -> Option<([u8; 16], Place)> {
        match self.next(0, Value::is_place)? {
            (id, Value::At(place)) => Some((id, place)),
            _ => None,
        }
    }

    /// Returns the next component, and whether it should do anything.
    pub fn next_switch(&mut self) -> Option<([u8; 16], bool)> {
        match self.next(1, |value| matches!(value, Value::Enabled(_)))? {
            (id, Value::Enabled(is_enabled)) => Some((id, is_enabled)),
            _ => None,
        }
    }

    /// Returns the next component that should rest.
    pub fn next_rest(&mut self) -> Option<[u8; 16]> {
        let next = self.next(1, |value| *value == Value::Resting);
        next.map(|(id, _)| id)
    }

    /// Returns the first in a line if it is right, and nothing while it could be for a new object.
    fn next(&mut self, line: usize, is_right: fn(&Value) -> bool) -> Option<([u8; 16], Value)> {
        let line = &mut self.waiting[line];
        let is_ready = self.objects.is_empty();
        line.pop_front_if(|(_, value)| is_ready && is_right(value))
    }

    /// Returns the name and the file of the model that the next new object needs.
    pub fn next_model(&mut self) -> Option<(String, Vec<u8>)> {
        let object = self.objects.front_mut()?;
        let model = std::mem::take(&mut object.model);
        (!model.is_empty()).then(|| (object.name.clone(), model))
    }

    /// Returns the next new object once its model was taken, and tells the sender about it.
    pub fn next_object(&mut self) -> Option<NewObject> {
        let object = self.objects.pop_front_if(|new| new.model.is_empty())?;
        self.made.push(object.id);
        if let Some(stream) = &mut self.stream {
            // The next look finds out by itself when nobody listens any more.
            let _ = stream.write_all(&ANSWER);
        }
        Some(object)
    }

    /// Returns the next object that has to go, once everything else is as it was.
    pub fn next_removal(&mut self) -> Option<[u8; 16]> {
        let is_ready = self.waiting.iter().all(VecDeque::is_empty);
        self.useless.pop_front_if(|_| is_ready)
    }
}

#[cfg(test)]
mod tests {
    use std::iter;
    use std::path::Path;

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

    fn rest(id: u8) -> Edit {
        Edit {
            now: Value::Resting,
            ..switch(id, true)
        }
    }

    fn rock(id: u8, model: Vec<u8>) -> NewObject {
        NewObject {
            parent: [100; 16],
            id: [id; 16],
            name: "rock.vmdl".to_owned(),
            model,
            json: r#"{"Name":"rock"}"#.to_owned(),
        }
    }

    /// Returns the end of the game, and where others reach it.
    fn open(name: &str) -> (PathBuf, Inbox) {
        let path = env::temp_dir().join(format!("lycan-{name}-{}.sock", process::id()));
        let inbox = Inbox::new(UnixListener::bind(&path).unwrap()).unwrap();
        (path, inbox)
    }

    fn join(path: &Path) -> Sender {
        join_scene(path, "pond")
    }

    fn join_scene(path: &Path, scene: &str) -> Sender {
        let stream = UnixStream::connect(path).unwrap();
        Sender::new(stream, scene).unwrap()
    }

    /// Returns this many senders and the other end, without any folder.
    fn connect_all<const N: usize>(name: &str) -> ([Sender; N], Inbox) {
        let (path, inbox) = open(name);
        let senders = [(); N].map(|()| join(&path));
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
    fn edits_arrive_on_a_map_with_a_long_name() {
        // Each letter has 3 bytes, so the last one is cut in half.
        let scene = "池".repeat(30);
        let (path, mut inbox) = open("scene");
        let mut sender = join_scene(&path, &scene);
        fs::remove_file(path).unwrap();
        send(&mut sender, &[shift(1, 5.0)]);
        inbox.look();
        assert!(inbox.is_for(scene.encode_utf16()));
        assert!(!inbox.is_for("池".encode_utf16()));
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
        let mut mixed = shift(1, 5.0);
        mixed.before = Value::Enabled(true);
        for edit in [shift(1, f32::NAN), mixed] {
            sender.push(&edit);
        }
        sender.add(EDIT, &shift(2, 5.0).write()[1..]);
        sender.add(OBJECT, &rock(2, Vec::new()).write()[..40]);
        sender.push(&shift(3, 5.0));
        let bytes: Vec<u8> = sender.waiting.drain(..).collect();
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
    fn edits_wait_until_the_game_has_all_new_objects() {
        let (mut sender, mut inbox) = connect("new");
        let rocks = [rock(5, vec![1, 2]), rock(6, vec![3])];
        rocks.iter().for_each(|rock| sender.create(rock));
        for edit in [shift(5, 7.0), rest(1), switch(2, false)] {
            sender.push(&edit);
        }
        sender.flush().unwrap();
        inbox.look();
        for rock in &rocks {
            assert_eq!((inbox.next_place(), inbox.next_rest()), (None, None));
            assert_eq!((inbox.next_switch(), inbox.next_object()), (None, None));
            sender.flush().unwrap();
            assert!(sender.is_welcome() && sender.is_busy());
            let model = Some((rock.name.clone(), rock.model.clone()));
            assert_eq!((inbox.next_model(), inbox.next_model()), (model, None));
            let object = inbox.next_object().unwrap();
            assert_eq!((object.parent, object.id), (rock.parent, rock.id));
            assert_eq!(object.json, rock.json);
        }
        sender.flush().unwrap();
        assert!(!sender.is_busy());
        assert_eq!(inbox.next_place(), Some(([5; 16], moved(7.0))));
        // Both are in one line, so none of them comes too early.
        assert_eq!(inbox.next_switch(), None);
        assert_eq!(inbox.next_rest(), Some([1; 16]));
        assert_eq!(inbox.next_rest(), None);
        assert_eq!(inbox.next_switch(), Some(([2; 16], false)));
        assert_eq!(inbox.next_removal(), None);
    }

    #[test]
    fn a_large_object_takes_several_frames() {
        let (mut sender, mut inbox) = connect("large");
        let model: Vec<u8> = (0..2 * CHUNKS * CHUNK).map(|i| (i % 251) as u8).collect();
        sender.create(&rock(5, model.clone()));
        let mut frames = 0;
        let found = loop {
            sender.flush().unwrap();
            inbox.look();
            frames += 1;
            if let Some((_, found)) = inbox.next_model() {
                break found;
            }
        };
        // Each of them takes all that the socket holds, which is more than a single chunk.
        assert!(found == model && (2..8).contains(&frames), "{frames}");
    }

    #[test]
    fn a_message_that_is_too_long_ends_the_connection() {
        let (mut sender, mut inbox) = connect("long");
        send(&mut sender, &[shift(1, 5.0)]);
        inbox.look();
        assert!(inbox.next_place().is_some());
        sender.waiting.push_back(OBJECT);
        sender.waiting.extend((LONGEST as u32 + 1).to_le_bytes());
        sender.flush().unwrap();
        inbox.look();
        assert_eq!(inbox.next_place(), Some(([1; 16], HOME)));
        assert!(sender.flush().is_err());
    }

    #[test]
    fn new_objects_go_last_and_before_those_of_the_next_sender() {
        let (path, mut inbox) = open("order");
        let mut first = join(&path);
        first.create(&rock(5, vec![1]));
        for edit in [shift(5, 7.0), switch(1, true), rest(1)] {
            first.push(&edit);
        }
        first.flush().unwrap();
        inbox.look();
        assert!(inbox.next_model().is_some() && inbox.next_object().is_some());
        assert!(inbox.next_place().is_some() && inbox.next_rest().is_some());

        // What it does not finish is no part of what the next one says.
        first.waiting.push_back(EDIT);
        first.flush().unwrap();
        inbox.look();
        drop(first);
        let mut second = join(&path);
        fs::remove_file(path).unwrap();
        second.create(&rock(5, vec![2]));
        second.create(&rock(6, vec![3]));
        second.flush().unwrap();
        inbox.look();
        second.flush().unwrap();
        assert!(second.is_welcome());
        assert_eq!((inbox.next_model(), inbox.next_removal()), (None, None));
        assert_eq!(inbox.next_place(), Some(([5; 16], HOME)));
        assert_eq!(inbox.next_removal(), None);
        // Only a change brings back what rested.
        let switches: Vec<_> = iter::from_fn(|| inbox.next_switch()).collect();
        assert!(switches.ends_with(&[([1; 16], false), ([1; 16], true)]));
        inbox.look();
        assert_eq!(inbox.next_model(), None);
        assert_eq!(inbox.next_removal(), Some([5; 16]));
        assert_eq!(inbox.next_removal(), None);

        inbox.look();
        assert_eq!(inbox.next_model(), Some(("rock.vmdl".to_owned(), vec![2])));
        assert!(inbox.next_object().is_some());
        // The game never gets the other one, so only the first one has to go.
        drop(second);
        inbox.look();
        assert_eq!((inbox.next_model(), inbox.next_object()), (None, None));
        assert_eq!(inbox.next_removal(), Some([5; 16]));
        assert_eq!(inbox.next_removal(), None);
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
        let map = Map::open(&samples[0].scene, 1024).unwrap().unwrap();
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
