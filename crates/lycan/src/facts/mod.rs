//! Reads what else there is to know about players and the world.
//!
//! Each group of channels has a file, and one that can't be read leaves the others alone.

mod calls;
mod fireworks;
mod fishing;
mod hooked;
mod looks;
mod motions;
mod moves;
mod ragdolls;
mod server;
mod social;
mod stored;
mod talk;
mod things;
mod world;

use lycan_recording::change::Channel;
use lycan_recording::gear::Gear;
use lycan_recording::motion::Motion;
use mat::{Addr, Memory, Process, Ptr64};

use self::calls::Calls;
use self::hooked::{Hooked, Source};
pub(crate) use self::looks::outfits;
use self::motions::Motions;
use self::talk::Talk;
pub use self::things::Thing;
use crate::error::{Error, Result};
use crate::game::{entries, find, text};
use crate::objects::{Object, Objects};
use crate::players::{Index, Sample};
use crate::ring::Kind;
use crate::server::owners;
use crate::session::INTERVAL;
use crate::types::game_object::GameObject;
use crate::types::guid::Guid;
use crate::types::mirror::Mirror;

/// Is how often in a row a group has to fail until it counts as broken.
///
/// The garbage collector can move an object between two reads, but not every time.
const FAILURES: u32 = 20;
/// Counts the looks in a second, which is often enough for what rarely changes.
const SECOND: u32 = 1000 / INTERVAL.as_millis() as u32;
/// Limits how far up a scene is followed, because garbage could lead around in a circle.
const HIGHEST: usize = 64;

/// Has the server first, because the others are only in Mouse Fishing.
const GROUPS: [Group; 15] = [
    Group {
        name: "the server",
        every: SECOND,
        read: server::read,
    },
    Group {
        name: "how people move",
        every: 1,
        read: moves::read,
    },
    Group {
        name: "swings and dandelions",
        every: 1,
        read: moves::carried,
    },
    Group {
        name: "fishing",
        every: 1,
        read: fishing::read,
    },
    Group {
        name: "bait and skins",
        every: SECOND,
        read: fishing::gear,
    },
    Group {
        name: "held hands and photo mode",
        every: 1,
        read: social::read,
    },
    Group {
        name: "emotes",
        every: 1,
        read: social::emotes,
    },
    Group {
        name: "voices",
        every: 1,
        read: social::voices,
    },
    Group {
        name: "outfits",
        every: SECOND,
        read: looks::read,
    },
    Group {
        name: "the wardrobe and the shop",
        every: 1,
        read: looks::dressing,
    },
    Group {
        name: "the weather",
        every: SECOND,
        read: world::weather,
    },
    Group {
        name: "raids",
        every: 1,
        read: world::raid,
    },
    Group {
        name: "animals, shells and swings",
        every: 1,
        read: things::read,
    },
    Group {
        name: "fireworks",
        every: 1,
        read: fireworks::read,
    },
    Group {
        name: "ragdolls",
        every: 1,
        read: ragdolls::read,
    },
];

/// Reads channels that belong together.
struct Group {
    /// Is what a message calls it.
    name: &'static str,
    /// Is after how many looks it is read again.
    every: u32,
    read: fn(&Look, &mut Facts) -> Result<()>,
}

/// Has what the groups read from.
#[derive(Debug)]
pub(crate) struct Look<'a> {
    pub(crate) sbox: &'a Process,
    pub(crate) objects: &'a Objects,
    pub(crate) index: &'a Index,
    pub(crate) samples: &'a [Sample],
}

impl Look<'_> {
    /// Reads the object at an address.
    fn read(&self, at: impl Into<Addr>) -> Result<Object> {
        Ok(self.objects.read(self.sbox, at)?)
    }

    /// Reads the object that a path in the code of the game leads to.
    fn at(&self, path: &str) -> Result<Object> {
        self.read(find(self.sbox, &self.objects.map, path)?)
    }

    /// Reads the object that a field leads to.
    fn follow(&self, object: &Object, field: &str) -> Result<Object> {
        self.read(object.get::<Ptr64>(field)?)
    }

    /// Returns the text that a field leads to, which is empty when there is none.
    fn text(&self, object: &Object, field: &str) -> Result<String> {
        let at: Ptr64 = object.get(field)?;
        match at.is_null() {
            true => Ok(String::new()),
            false => Ok(text(self.sbox, at.into())?),
        }
    }

    /// Returns where the items of the `List` are that a field leads to.
    fn list(&self, object: &Object, field: &str) -> Result<Vec<Ptr64>> {
        let list = self.follow(object, field)?;
        Ok(entries(self.sbox, list.get("_items")?, list.get("_size")?)?)
    }

    /// Returns the first items of an array of structs.
    fn items<T: Mirror>(&self, array: Ptr64, count: i32) -> Result<Vec<T>> {
        self.objects.check_items::<T>(self.sbox, array)?;
        Ok(entries(self.sbox, array, count)?)
    }

    /// Reads all live components of a class.
    fn components(&self, class: &str) -> Result<Vec<Object>> {
        let class = find(self.sbox, &self.objects.map, class)?;
        let found = self.index.all(self.sbox, class)?.into_iter();
        found.map(|at| self.read(at)).collect()
    }

    /// Returns the player that a connection controls.
    fn owned_by(&self, connection: Guid) -> Result<Option<usize>> {
        let owners = owners(self.sbox, &self.objects.map, self.samples)?;
        Ok(owners.iter().position(|owner| *owner == connection))
    }

    /// Returns an object of the scene and everything above it, up to the scene itself.
    fn above(&self, object: Ptr64<GameObject>) -> Result<Vec<Ptr64<GameObject>>> {
        let mut found = Vec::new();
        let mut at = object;
        while !at.is_null() && found.len() < HIGHEST {
            found.push(at);
            at = self.sbox.read::<GameObject>(at)?.parent;
        }
        Ok(found)
    }

    /// Returns the player that a component is a part of.
    fn player_of(&self, component: &Object) -> Result<Option<usize>> {
        let above = self.above(component.get("GameObject")?)?;
        let is_part = |sample: &Sample| {
            let object = sample.mouse.as_ref().map(|mouse| mouse.get("GameObject"));
            object.is_some_and(|object| object.is_ok_and(|object| above.contains(&object)))
        };
        Ok(self.samples.iter().position(is_part))
    }

    /// Returns whether this is Mouse Fishing, which most groups need.
    fn is_mouse(&self) -> bool {
        self.samples.iter().any(|sample| sample.mouse.is_some())
    }

    /// Reads every player in Mouse Fishing, and only fails after all of them had their turn.
    fn each(&self, mut read: impl FnMut(usize, &Object) -> Result<()>) -> Result<()> {
        let mut result = Ok(());
        for (player, sample) in self.samples.iter().enumerate() {
            if let Some(mouse) = &sample.mouse {
                result = read(player, mouse).and(result);
            }
        }
        result
    }
}

/// Has what was found in one look.
#[derive(Debug, Default)]
pub(crate) struct Facts {
    pub(crate) list: Vec<Fact>,
    /// Has what animations follow, with the place of the player in the samples.
    pub(crate) motions: Vec<(usize, Motion)>,
    /// Has where animals, shells, swings and fireworks are.
    pub(crate) things: Vec<Thing>,
    /// Has a message for each group that broke.
    pub(crate) broken: Vec<String>,
}

/// Tells how something is, or that it happened.
#[derive(Debug)]
pub(crate) struct Fact {
    /// Is the place of the player in the samples, or nothing for the world.
    pub(crate) player: Option<usize>,
    pub(crate) channel: Channel,
    pub(crate) value: [Word; 3],
}

/// Is a part of a value, which only becomes a number in a file.
#[derive(Debug)]
pub(crate) enum Word {
    Number(u32),
    Text(String),
    /// Is the place of a player in the samples.
    Player(usize),
}

impl Facts {
    /// Adds a fact, whose value has 0 for the words that are left out.
    fn add<const N: usize>(&mut self, player: Option<usize>, channel: Channel, words: [Word; N]) {
        let mut words = words.into_iter();
        self.list.push(Fact {
            player,
            channel,
            value: std::array::from_fn(|_| words.next().unwrap_or(Word::Number(0))),
        });
    }

    /// Returns those that are about fishing, as recordings would have them.
    fn gear(self) -> Vec<(usize, Gear)> {
        let gear = self.list.into_iter().filter_map(|fact| {
            let mut texts = Vec::new();
            let value = fact.value.map(|word| match word {
                Word::Number(number) => number,
                Word::Text(text) => {
                    texts.push(text.into());
                    texts.len() as u32 - 1
                }
                Word::Player(player) => player as u32,
            });
            Some((fact.player?, Gear::read(fact.channel, value, &texts)?))
        });
        gear.collect()
    }

    /// Tells that a group broke.
    fn leave_out(&mut self, group: &str, e: &Error) {
        self.broken.push(format!("leaving out {group}: {e}"));
    }
}

impl From<u32> for Word {
    fn from(number: u32) -> Self {
        Word::Number(number)
    }
}

impl From<bool> for Word {
    fn from(is_so: bool) -> Self {
        Word::Number(is_so.into())
    }
}

impl From<i32> for Word {
    /// Keeps the bits, so that a reader gets the sign back.
    fn from(number: i32) -> Self {
        Word::Number(number.cast_unsigned())
    }
}

impl From<String> for Word {
    fn from(text: String) -> Self {
        Word::Text(text)
    }
}

/// Returns a part of a whole in percent.
fn percent(part: f32) -> i32 {
    (part * 100.0).round() as i32
}

/// Reads each group as often as it needs.
#[derive(Debug, Default)]
pub(crate) struct Watch {
    /// Counts the looks.
    looks: u32,
    /// Counts those at what people have for fishing.
    gear_looks: u32,
    failures: [Failures; GROUPS.len()],
    calls: Calls,
    talk: Talk,
    motions: Motions,
    hooked: Hooked,
    /// Belongs to those that remember something.
    memory_failures: [Failures; 4],
}

impl Watch {
    /// Takes what happens from the hooks, whose events are at this address.
    pub(crate) fn use_hooks(&mut self, ring: Addr) {
        self.hooked = Hooked::new(ring);
    }

    /// Returns whether there are hooks, even if they can still miss something.
    pub(crate) fn has_hooks(&self) -> bool {
        self.hooked.is_there()
    }

    /// Returns whether hooks tell everything, so that nobody has to listen.
    pub(crate) fn is_hooked(&self) -> bool {
        self.hooked.source() == Source::Hooks
    }

    /// Notices what others called since the last time.
    pub(crate) fn listen(&mut self, look: &Look) {
        if look.is_mouse() && !self.is_hooked() {
            self.calls.listen(look);
        }
    }

    /// Notices the signals to animations since the last time.
    pub(crate) fn listen_to_motions(&mut self, look: &Look) {
        if !self.is_hooked() {
            self.motions.listen(look);
        }
    }

    /// Reads only where things are and what animations follow, and leaves out what can't be read right now.
    pub(crate) fn motions(&mut self, look: &Look) -> (Vec<(usize, Motion)>, Vec<Thing>) {
        let mut facts = Facts::default();
        if look.is_mouse() {
            // Whatever is missing now most likely comes with the next look.
            let _ = self.hear(look, &mut facts);
            // Whoever only wants motions never asks for calls, which would pile up.
            self.calls.forget();
            let _ = things::read(look, &mut facts);
            let _ = fireworks::read(look, &mut facts);
            let _ = ragdolls::read(look, &mut facts);
            let _ = self.motions.read(look, &mut facts, self.hooked.source());
        }
        (facts.motions, facts.things)
    }

    /// Reads only what people have for fishing, and whether they slide, fly or dress, and leaves out what can't be read right now.
    pub(crate) fn gear(&mut self, look: &Look) -> Vec<(usize, Gear)> {
        let mut facts = Facts::default();
        if look.is_mouse() {
            // Whatever is missing now most likely comes with the next look.
            let _ = fishing::read(look, &mut facts);
            let _ = moves::read(look, &mut facts);
            let _ = moves::carried(look, &mut facts);
            if self.gear_looks.is_multiple_of(SECOND) {
                let _ = fishing::gear(look, &mut facts);
                let _ = looks::dressing(look, &mut facts);
            }
        }
        self.gear_looks = self.gear_looks.wrapping_add(1);
        facts.gear()
    }

    /// Forgets calls and signals, because those from a time without players have no capture.
    pub(crate) fn pause(&mut self) {
        self.calls = Calls::default();
        self.motions = Motions::default();
        self.hooked.pause();
    }

    /// Takes what the hooks told since the last time.
    fn hear(&mut self, look: &Look, facts: &mut Facts) -> Result<()> {
        for event in self.hooked.read(look, facts)? {
            match event.kind {
                Kind::Signal => self.motions.hear(&event),
                Kind::Call => self.calls.hear(event),
            }
        }
        Ok(())
    }

    /// Reads the groups whose turn it is.
    pub(crate) fn read(&mut self, look: &Look) -> Facts {
        let mut facts = Facts::default();
        let count = if look.is_mouse() { GROUPS.len() } else { 1 };
        for (group, failures) in GROUPS.iter().zip(&mut self.failures).take(count) {
            if self.looks.is_multiple_of(group.every)
                && let Some(e) = failures.count((group.read)(look, &mut facts))
            {
                facts.leave_out(group.name, &e);
            }
        }
        if look.is_mouse() {
            let hooked = self.hear(look, &mut facts);
            facts.add(None, Channel::Hooked, [self.is_hooked().into()]);
            let source = self.hooked.source();
            let calls = self.calls.read(look, &mut facts);
            let talk = self.talk.read(look, &mut facts, source);
            let motions = self.motions.read(look, &mut facts, source);
            let results = [
                ("notes, rank-ups and photos", calls),
                ("chat and gestures", talk),
                ("animations", motions),
                ("what the hooks tell", hooked),
            ];
            for ((name, result), failures) in results.into_iter().zip(&mut self.memory_failures) {
                if let Some(e) = failures.count(result) {
                    facts.leave_out(name, &e);
                }
            }
        }
        self.looks = self.looks.wrapping_add(1);
        facts
    }
}

/// Counts how often in a row a group failed.
#[derive(Clone, Copy, Debug, Default)]
struct Failures(u32);

impl Failures {
    /// Returns the error once it came too often in a row to be a coincidence.
    fn count(&mut self, result: Result<()>) -> Option<Error> {
        let Err(e) = result else {
            self.0 = 0;
            return None;
        };
        self.0 = self.0.saturating_add(1);
        (self.0 == FAILURES).then_some(e)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::thread::sleep;

    use super::*;
    use crate::session::{Session, State};

    #[test]
    #[ignore = "needs s&box running with a player in Mouse Fishing, on a server that others can join"]
    fn facts_are_read_from_the_running_game() {
        let mut session = Session::find().unwrap();
        let mut found = HashSet::new();
        let mut things = HashSet::new();
        for _ in 0..3 * SECOND {
            if let State::Playing(samples) = session.players().unwrap() {
                session.listen(&samples);
                let facts = session.facts(&samples);
                assert!(facts.broken.is_empty(), "{:?}", facts.broken);
                found.extend(facts.list.iter().map(|fact| fact.channel));
                if things.is_empty() {
                    println!("{:#?}", facts.things);
                }
                things.extend(facts.things.into_iter().map(|thing| thing.name));
                assert!(!session.outfits(&samples).is_empty());
                let gear = session.gear(&samples).into_iter();
                let fliers = gear.filter(|(_, gear)| matches!(gear, Gear::Flies(_)));
                assert_eq!(
                    fliers.count(),
                    samples.len(),
                    "the live view misses flights"
                );
            }
            sleep(INTERVAL);
        }
        let always = [
            Channel::Ping,
            Channel::Joined,
            Channel::ServerName,
            Channel::PlayerLimit,
            Channel::Ground,
            Channel::Input,
            Channel::ClimbInput,
            Channel::Slide,
            Channel::Swim,
            Channel::Scramble,
            Channel::Ride,
            Channel::Push,
            Channel::Swing,
            Channel::Dandelion,
            Channel::Ragdoll,
            Channel::Stage,
            Channel::Bite,
            Channel::Bobber,
            Channel::Fish,
            Channel::Catch,
            Channel::ShownFish,
            Channel::Bait,
            Channel::RodSkin,
            Channel::BobberSkin,
            Channel::Emote,
            Channel::HeldHand,
            Channel::PhotoMode,
            Channel::PhotoAim,
            Channel::Speaking,
            Channel::Outfit,
            Channel::Dressing,
            Channel::Weather,
            Channel::Raid,
            Channel::RaidScore,
        ];
        for channel in always {
            assert!(found.contains(&channel), "{channel:?} is missing");
        }
        // Animals come and go, but the map always has two shells.
        let shells = things.iter().filter(|name| name.starts_with("shell"));
        assert_eq!(shells.count(), 2);
    }

    #[test]
    fn a_group_is_only_broken_when_it_keeps_failing_and_that_is_told_once() {
        let mut failures = Failures::default();
        let mut told = |failed: bool, times: u32| {
            let mut result = || failures.count(if failed { Err(Error::Nobody) } else { Ok(()) });
            (0..times).filter(|_| result().is_some()).count()
        };
        assert_eq!(told(true, FAILURES - 1), 0);
        assert_eq!(told(false, 1), 0);
        assert_eq!(told(true, FAILURES - 1), 0);
        assert_eq!(told(true, 10 * FAILURES), 1);
        assert_eq!(told(false, 1), 0);
        assert_eq!(told(true, FAILURES), 1);
    }
}
