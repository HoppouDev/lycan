//! Notices what others do that reaches this computer only as a call, and is over right away.
//!
//! The game limits how often others may call something, and so it remembers when each of them last did.

use std::mem;
use std::time::Instant;

use lycan_recording::change::Channel;
use mat::Ptr64;

use super::{Facts, Look, stored};
use crate::error::Result;
use crate::game::text;
use crate::players::Sample;
use crate::ring;
use crate::server::owners;
use crate::types::call::CallEntry;
use crate::types::guid::Guid;

const CALLS: &str = "[package.pom.mouse_fishing!Sandbox.RpcGuard._buckets]";

/// Is in the place of a direction that can't be read.
pub(super) const LOST: i32 = 5;

/// Are calls that other channels already have, with more to know about them.
const KNOWN: [&str; 6] = [
    "AddToLogBroadcast",
    "AnimatorJump",
    "BroadcastChatMessage",
    "BroadcastInput",
    "BroadcastInputSound",
    "StartAction",
];

/// Follows the calls of others, and with hooks also those of the player at this computer.
#[derive(Debug)]
pub(super) struct Calls {
    /// Has the calls as they were last, and nothing before the first look at them.
    known: Option<Vec<CallEntry>>,
    /// Has the events that no capture has yet.
    events: Vec<Event>,
    /// Tells how the last look went.
    result: Result<()>,
}

/// Is something that a player did.
#[derive(Debug)]
struct Event {
    /// Is the connection of the player, or nothing for the one at this computer.
    player: Option<Guid>,
    channel: Channel,
    /// Is where a note went, as far as it could be read.
    direction: Option<i32>,
    /// Is the class and method of a call that has no channel of its own.
    name: Option<String>,
    at: Instant,
}

impl Default for Calls {
    fn default() -> Self {
        Calls {
            known: None,
            events: Vec::new(),
            result: Ok(()),
        }
    }
}

impl Calls {
    /// Notices the calls since the last time.
    pub(super) fn listen(&mut self, look: &Look) {
        self.result = self.notice(look);
    }

    /// Notices a call that the hooks saw.
    pub(super) fn hear(&mut self, call: ring::Event) {
        let method = call.text.rsplit('.').next().unwrap_or_default();
        if KNOWN.contains(&method) {
            return;
        }
        let channel = channel(method).unwrap_or(Channel::Call);
        let player = Guid(call.id);
        self.events.push(Event {
            player: (player != Guid::default()).then_some(player),
            channel,
            direction: None,
            name: (channel == Channel::Call).then_some(call.text),
            at: call.at,
        });
    }

    /// Forgets the events that no capture has yet.
    pub(super) fn forget(&mut self) {
        self.events.clear();
    }

    /// Adds the events since the last time.
    pub(super) fn read(&mut self, look: &Look, facts: &mut Facts) -> Result<()> {
        if !self.events.is_empty() {
            let owners = owners(look.sbox, &look.objects.map, look.samples)?;
            for event in self.events.drain(..) {
                let player = event.of(look.samples, &owners);
                let ago = event.at.elapsed().as_millis() as u32;
                if let Some(name) = event.name {
                    // A server without a player of its own calls something too.
                    facts.add(player, event.channel, [ago.into(), name.into()]);
                    continue;
                }
                // Whoever left has no player any more.
                let Some(player) = player else {
                    continue;
                };
                let value = match event.channel {
                    Channel::Note => {
                        // The players were read again since then, in case the garbage collector moved them.
                        let lost = || event.player.and_then(|player| direction(look, player));
                        event.direction.or_else(lost).unwrap_or(LOST)
                    }
                    _ => 0,
                };
                facts.add(Some(player), event.channel, [ago.into(), value.into()]);
            }
        }
        mem::replace(&mut self.result, Ok(()))
    }

    fn notice(&mut self, look: &Look) -> Result<()> {
        let list = look.at(CALLS)?;
        let entries: Ptr64 = list.get("_entries")?;
        let calls: Vec<CallEntry> = match entries.is_null() {
            // Nobody has called anything yet.
            true => Vec::new(),
            false => look.items(entries, list.get("_count")?)?,
        };
        let mut events = Vec::new();
        for call in new_calls(self.known.as_deref(), &calls) {
            let at = Instant::now();
            let Some(channel) = channel(&text(look.sbox, call.name.into())?) else {
                continue;
            };
            let is_note = channel == Channel::Note;
            events.push(Event {
                player: Some(call.caller),
                channel,
                // The next note replaces it, so this can't wait for the capture.
                direction: is_note.then(|| direction(look, call.caller)).flatten(),
                name: None,
                at,
            });
        }
        // All of them stay new when one can't be read.
        self.events.append(&mut events);
        self.known = Some(calls);
        Ok(())
    }
}

impl Event {
    /// Returns the place of the player in the samples, whose owners are in the same order.
    fn of(&self, samples: &[Sample], owners: &[Guid]) -> Option<usize> {
        match self.player {
            Some(player) => owners.iter().position(|owner| *owner == player),
            None => samples.iter().position(|sample| sample.is_local),
        }
    }
}

/// Returns the channel that only consists of calls to this method.
fn channel(method: &str) -> Option<Channel> {
    match method {
        "BroadcastInputSound" => Some(Channel::Note),
        "BroadcastRankUpFX" => Some(Channel::RankUp),
        "TakePhotoFx" => Some(Channel::PhotoTaken),
        _ => None,
    }
}

/// Returns the calls that came since the list was `known`.
fn new_calls<'a>(known: Option<&[CallEntry]>, now: &'a [CallEntry]) -> Vec<&'a CallEntry> {
    let Some(known) = known else {
        return Vec::new();
    };
    // A list only grows, so another one belongs to a copy of the gamemode that was loaded since.
    let is_same = |(before, now): (&CallEntry, &CallEntry)| before.hash_code == now.hash_code;
    if known.len() > now.len() || !known.iter().zip(now).all(is_same) {
        return Vec::new();
    }
    let before = known.iter().map(Some).chain(std::iter::repeat(None));
    let is_new = |(call, before): &(&CallEntry, Option<&CallEntry>)| {
        before.is_none_or(|before| before.last != call.last)
    };
    let new = now.iter().zip(before).filter(is_new);
    new.map(|(call, _)| call).collect()
}

/// Returns where the last note of a player went, which the call before its sound left with the animations.
fn direction(look: &Look, player: Guid) -> Option<i32> {
    let player = look.owned_by(player).ok()??;
    let mouse = look.samples[player].mouse.as_ref()?;
    let animation = look.follow(mouse, "PlayerAnimationController").ok()?;
    let model = look.follow(&animation, "PlayerModel").ok()?;
    let [direction] = stored::read(look, &model, ["fish_input_type"]).ok()?;
    direction
}

#[cfg(test)]
mod tests {
    use mat::bytemuck::Zeroable;

    use super::*;
    use crate::players::tests::sample;

    /// Returns calls with these hash codes and times.
    fn calls<const N: usize>(calls: [(u32, f32); N]) -> [CallEntry; N] {
        calls.map(|(hash_code, time)| CallEntry {
            hash_code,
            last: [1.0, time],
            ..CallEntry::zeroed()
        })
    }

    /// Returns the hash codes of the calls that are new.
    fn new(known: Option<&[CallEntry]>, now: &[CallEntry]) -> Vec<u32> {
        let calls = new_calls(known, now);
        calls.iter().map(|call| call.hash_code).collect()
    }

    #[test]
    fn a_call_without_a_caller_is_from_the_player_at_this_computer() {
        let mut samples = ["other", "own"].map(|name| sample(name, "map"));
        samples[0].is_local = false;
        samples[1].is_local = true;
        let owners = [Guid([1; 16]), Guid([2; 16])];
        let mut calls = Calls::default();
        for (id, text) in [
            (0, "Some.TakePhotoFx"),
            (1, "SwingSeat.Push"),
            (1, "Some.BroadcastInput"),
            (9, "SwingSeat.Push"),
        ] {
            calls.hear(ring::Event {
                kind: ring::Kind::Call,
                id: [id; 16],
                text: text.to_owned(),
                at: Instant::now(),
            });
        }
        let found: Vec<_> = calls
            .events
            .iter()
            .map(|event| (event.channel, event.of(&samples, &owners)))
            .collect();
        let expected = [
            (Channel::PhotoTaken, Some(1)),
            (Channel::Call, Some(0)),
            (Channel::Call, None),
        ];
        assert_eq!(found, expected);
        calls.forget();
        assert!(calls.events.is_empty());
    }

    #[test]
    fn only_calls_since_the_last_look_are_new() {
        let before = calls([(7, 1.0), (8, 1.0)]);
        assert!(new(None, &before).is_empty());
        assert!(new(Some(&before), &before).is_empty());
        let now = calls([(7, 1.0), (8, 1.5), (9, 1.5)]);
        assert_eq!(new(Some(&before), &now), [8, 9]);
        assert_eq!(new(Some(&[]), &now), [7, 8, 9]);
    }

    #[test]
    fn the_calls_of_another_list_are_not_new() {
        let before = calls([(7, 1.0), (8, 1.0)]);
        assert!(new(Some(&before), &calls([(7, 2.0)])).is_empty());
        assert!(new(Some(&before), &calls([(7, 2.0), (9, 2.0)])).is_empty());
    }
}
