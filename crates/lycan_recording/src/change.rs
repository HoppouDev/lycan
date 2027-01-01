//! Tells what else changed or happened, and loads it.

use std::io::ErrorKind;
use std::path::Path;

use bytemuck::{CheckedBitPattern, Pod, Zeroable, cast, cast_slice, checked};

use crate::capture::Captures;
use crate::error::Error;
use crate::format::{CHANGES, Capture, Entry, TEXTS};
use crate::id::PlayerId;
use crate::recording::lines;

/// Is in the place of a player for what is about the world.
const WORLD: i32 = -2;

/// Tells what a [`Change`] is about.
///
/// The value has up to three numbers, and those that are not described here are 0.
/// A number that can be negative is an `i32`.
/// A text is its line in `texts.txt`, and an empty one stands for nothing.
/// Old recordings have these numbers, so none may change or get another meaning.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, CheckedBitPattern)]
pub enum Channel {
    /// Has the time that an answer from a player takes, in milliseconds.
    Ping = 1,
    /// Has the lower and the upper half of when a player joined, as a unix time in milliseconds.
    Joined = 2,
    /// Has the server's name as a text.
    ServerName = 3,
    /// Has how many people fit on the server.
    PlayerLimit = 4,
    /// Has 1 for standing on something, and 0 in the air.
    Ground = 5,
    /// Has where the player wants to go, and how much of their speed they want in percent.
    ///
    /// The direction is in whole degrees from above -180 to 180, with 0 along +x and 90 along +y.
    Input = 6,
    /// Has where somebody who climbs wants to go, first right and then up, both in percent from -100 to 100.
    ClimbInput = 7,
    /// Has 1 for sliding.
    Slide = 8,
    /// Has 1 for swimming.
    Swim = 9,
    /// Has 1 for scrambling up a wall.
    Scramble = 10,
    /// Has 1 for standing on an animal or 2 for climbing it, and then its name in `things.txt` as a text.
    Ride = 11,
    /// Has 1 for pushing something.
    Push = 12,
    /// Has 1 for being on a swing.
    Swing = 13,
    /// Has 1 for flying with a dandelion.
    Dandelion = 14,
    /// Has 1 for lying around as a ragdoll.
    Ragdoll = 15,
    /// Has how far somebody got with fishing.
    ///
    /// This is 0 for not at all, 1 for aiming, 2 for casting, 3 for waiting for a bite, and 4 for the minigame.
    Stage = 16,
    /// Has 1 for a bite, until the player starts with the minigame.
    Bite = 17,
    /// Has the place of the bobber along x, y and z in whole game units.
    ///
    /// It stays where a cast ended until the next one moves it.
    Bobber = 18,
    /// Has the kind of the fish in the minigame as a text.
    Fish = 19,
    /// Has a fish that was caught, for as long as the player holds it.
    ///
    /// First comes its kind as a text, then its length in hundredths of a centimeter, and then 1 if it is shiny.
    Catch = 20,
    /// Has the fish that somebody shows to others, in the same way as [`Channel::Catch`].
    ShownFish = 21,
    /// Has the bait as a text.
    Bait = 22,
    /// Has the skin of the rod as a text.
    RodSkin = 23,
    /// Has the skin of the bobber as a text.
    BobberSkin = 24,
    /// Is a note of the minigame that somebody hit or missed.
    ///
    /// The player at this computer is only in here with [hooks](Channel::Hooked).
    /// First comes how many milliseconds before the capture this was.
    /// Then comes 0 for up, 1 for down, 2 for left, 3 for right, 4 for a miss, and 5 when this got lost.
    Note = 25,
    /// Is a new rank of somebody, with how many milliseconds before the capture they got it.
    ///
    /// The player at this computer is only in here with [hooks](Channel::Hooked).
    RankUp = 26,
    /// Is a photo that somebody took, with how many milliseconds before the capture this was.
    ///
    /// The player at this computer is only in here with [hooks](Channel::Hooked).
    PhotoTaken = 27,
    /// Has what somebody does until they end it, with up to three at once and the lowest number first.
    ///
    /// This is 3 for clapping, 4 for sitting, 5 for scaring others, 6 for being afraid, and 13 for offering a hand.
    Emote = 28,
    /// Is a gesture, with 2 for a wave, 7 for a nod, and 8 for shaking the head.
    ///
    /// Without [hooks](Channel::Hooked) the same one twice in a row only counts once, because the game does not tell them apart.
    Gesture = 29,
    /// Has 1 for holding a hand with the left one or 2 with the right one, and then whose it is as a line in `players.txt`.
    HeldHand = 30,
    /// Has 1 for taking photos in first person, and 2 for taking selfies.
    PhotoMode = 31,
    /// Has where somebody in photo mode aims, and how far they zoomed in.
    ///
    /// First comes how far down and then how far left of the body this is, both in whole degrees.
    /// In a selfie this is how the arm holds the camera, which always looks at the head.
    /// Then comes the zoom in percent, with a view of 140 degrees at 0 and one of 5 degrees at 100.
    PhotoAim = 32,
    /// Has 1 for being heard in the voice chat, until half a second after the last sound.
    Speaking = 33,
    /// Is a message in the chat, as a text.
    Chat = 34,
    /// Has what somebody looks like as a text, such as `hair=hair_2 hair_color=#4f3621 top=dress_1`.
    ///
    /// Parts that they do without, such as glasses, are not in there.
    Outfit = 35,
    /// Has 1 for changing the looks in front of the wardrobe, and 2 for trying on clothes in the shop.
    Dressing = 36,
    /// Has the weather as a text, such as `rain`.
    Weather = 37,
    /// Has how far a raid is, then how it ended, and then its fish as a text.
    ///
    /// A raid is at 0 when there is none, 1 while people can join, 2 while they fish, 3 while it ends, and 4 after that.
    /// It ended with 1 for a success, 2 for a failure, and 3 when nobody joined, while 0 means not yet.
    /// The fish is known from the start of the fishing.
    Raid = 38,
    /// Has 1 for taking part in a raid, and then how much somebody did for it.
    RaidScore = 39,
    /// Has a value that the animations of a player follow, with its name in the game as a text first.
    ///
    /// Then comes 0 for a number, 1 for a text, and 2 for a direction, and then the value itself.
    /// A number has the bits of an `f32`, and a direction has the pitch in its lower and the yaw in its upper half.
    /// Each name counts on its own, and [`Motion`](crate::motion::Motion) reads them.
    /// Those of an animal have no player, and its name in `things.txt` in front, such as `duck 3f2a91c0/steer`.
    Motion = 40,
    /// Is a signal to the animations of a player, such as the one for a jump.
    ///
    /// First comes how many milliseconds before the capture this was, then its name, and then its value as a text.
    /// Those of an animal are named as in [`Channel::Motion`].
    Signal = 41,
    /// Has how far the whole body of a player is tilted, first down and then to its right, in tenths of a degree.
    Tilt = 42,
    /// Is a call that a player sent to others and that has no channel of its own, such as `SwingSeat.Push`.
    ///
    /// First comes how many milliseconds before the capture this was, and then its class and method as a text.
    /// Only [hooks](Channel::Hooked) tell these, and those of somebody without a player belong to the world.
    Call = 43,
    /// Has 1 while hooks in the game tell what happens, so that no note, rank-up, photo, gesture or signal is missing.
    ///
    /// Without them, short events can get lost, and those of the player at this computer are missing.
    Hooked = 44,
    /// Has how a thing is turned, with its name in `things.txt` as a text first.
    ///
    /// Then come x, y, z and w of a quaternion with z up, each as an `i16` with 32767 for 1, and the first one in the lower half.
    /// Each name counts on its own, and [`turn`](crate::turn) reads them.
    ThingTurn = 45,
    /// Has how a limb of a player who lies around as a ragdoll is turned in the world, with the name of its bone as a text first.
    ///
    /// Then comes its rotation as in [`Channel::ThingTurn`], and [`Motion`](crate::motion::Motion) reads it.
    LimbTurn = 46,
    /// Has where the hips of a ragdoll are in the world, as the bits of x, y and z in inches with z up.
    HipPlace = 47,
}

impl Channel {
    /// Returns whether a change tells that something happened, rather than how it is from now on.
    pub fn is_event(self) -> bool {
        use Channel::{Call, Chat, Gesture, Note, PhotoTaken, RankUp, Signal};
        matches!(
            self,
            Note | RankUp | PhotoTaken | Gesture | Chat | Signal | Call
        )
    }

    /// Returns whether the first number says what the others are about, so that each one of them counts on its own.
    pub fn is_named(self) -> bool {
        matches!(
            self,
            Channel::Motion | Channel::ThingTurn | Channel::LimbTurn
        )
    }
}

/// Holds what is different from now on, or what happened when its channel is an [event](Channel::is_event).
///
/// Something different stays so until the next change of the same channel and [name](Channel::is_named), or until the player is missing from a capture.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Pod, Zeroable)]
pub struct Change {
    /// Is the player's line in `players.txt`, or [`WORLD`].
    player: i32,
    /// Is the number of a [`Channel`].
    channel: u32,
    /// Is as the channel describes it.
    value: [u32; 3],
}

impl Change {
    /// Creates a change of a player, or of the world without one.
    pub fn new(player: Option<PlayerId>, channel: Channel, value: [u32; 3]) -> Self {
        Change {
            // An id has fewer bits, so it is never negative here.
            player: player.map_or(WORLD, |player| player.index() as i32),
            channel: channel as u32,
            value,
        }
    }

    /// Returns whom this is about, and nobody when it is about the world.
    pub fn player(&self) -> Option<PlayerId> {
        PlayerId::new(self.player.try_into().ok()?)
    }

    /// Returns what this is about, unless a newer version of this program wrote it.
    pub fn channel(&self) -> Option<Channel> {
        checked::try_cast(self.channel).ok()
    }

    /// Returns what the channel has from now on.
    pub fn value(&self) -> [u32; 3] {
        self.value
    }
}

impl From<Change> for Entry {
    /// Puts a change into the slot of a capture, because both have the same size.
    fn from(change: Change) -> Self {
        cast(change)
    }
}

/// Holds all changes of a recording in memory.
#[derive(Debug, Default)]
pub struct Changes {
    captures: Captures,
    texts: Vec<String>,
}

impl Changes {
    /// Loads the changes of the recording in `folder`, of which older recordings have none.
    ///
    /// # Errors
    ///
    /// Fails when a file can't be read, or is no part of a recording.
    pub fn open(folder: &Path) -> Result<Self, Error> {
        let captures = match Captures::open(&folder.join(CHANGES)) {
            Err(Error::Read(e)) if e.kind() == ErrorKind::NotFound => return Ok(Changes::default()),
            captures => captures?,
        };
        // A new text is written before the first change with it, so all of them are there by now.
        let texts = lines(&folder.join(TEXTS))?;
        Ok(Changes { captures, texts })
    }

    /// Creates changes from their captures and texts.
    pub(crate) fn new(captures: Captures, texts: Vec<String>) -> Self {
        Changes { captures, texts }
    }

    /// Counts the moments at which something changed.
    pub fn len(&self) -> usize {
        self.captures.len()
    }

    /// Returns whether nothing changed.
    pub fn is_empty(&self) -> bool {
        self.captures.is_empty()
    }

    /// Returns a moment at which something changed, with everything that did.
    ///
    /// # Panics
    ///
    /// Panics when there are not that many moments.
    pub fn get(&self, index: usize) -> (&Capture, &[Change]) {
        let (capture, slots) = self.captures.get(index);
        (capture, cast_slice(slots))
    }

    /// Returns the texts that values refer to by their line.
    pub fn texts(&self) -> &[String] {
        &self.texts
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::id::MapId;
    use crate::time::UnixTime;

    /// Is the size of a slot that programs which read recordings rely on.
    const SLOT: usize = 20;

    #[test]
    fn a_change_has_the_documented_bytes() {
        let change = Change::new(Some(7.into()), Channel::Joined, [1, 2, 3]);
        let numbers: Vec<i32> = cast_slice(&[change]).to_vec();
        assert_eq!(numbers, [7, 2, 1, 2, 3]);
        let change = Change::new(None, Channel::PlayerLimit, [64, 0, 0]);
        let numbers: Vec<i32> = cast_slice(&[change]).to_vec();
        assert_eq!(numbers, [-2, 4, 64, 0, 0]);
        assert_eq!((change.player(), size_of::<Change>()), (None, SLOT));
        assert_eq!(change.channel(), Some(Channel::PlayerLimit));
    }

    #[test]
    fn channels_of_newer_versions_are_unknown() {
        let change: Change = cast([0, u32::MAX, 1, 2, 3]);
        assert_eq!((change.channel(), change.value()), (None, [1, 2, 3]));
        assert_eq!(change.player(), Some(PlayerId::YOU));
    }

    #[test]
    fn changes_are_loaded_up_to_the_last_whole_moment() {
        let folder = std::env::temp_dir().join(format!("lycan-changes-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        assert!(Changes::open(&folder).unwrap().is_empty());

        let name = Change::new(None, Channel::ServerName, [1, 0, 0]);
        let ping = Change::new(Some(PlayerId::YOU), Channel::Ping, [30, 0, 0]);
        let mut written = Captures::default();
        for (time, changes) in [(1000, &[name, ping][..]), (2000, &[ping])] {
            let slots = changes.iter().map(|change| Entry::from(*change));
            written.push(UnixTime::from_millis(time), MapId::default(), slots);
        }
        let bytes = written.as_bytes();
        fs::write(folder.join(CHANGES), &bytes[..bytes.len() - 1]).unwrap();
        fs::write(folder.join(TEXTS), "bait\npond\n").unwrap();
        let changes = Changes::open(&folder).unwrap();
        fs::remove_dir_all(&folder).unwrap();

        assert_eq!(changes.len(), 1);
        let (capture, found) = changes.get(0);
        assert_eq!(capture.time(), UnixTime::from_millis(1000));
        assert_eq!(found, [name, ping]);
        assert_eq!(changes.texts()[name.value()[0] as usize], "pond");
    }
}
