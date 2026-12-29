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
use crate::server::owners;
use crate::types::call::CallEntry;
use crate::types::guid::Guid;

const CALLS: &str = "[package.pom.mouse_fishing!Sandbox.RpcGuard._buckets]";

/// Is in the place of a direction that can't be read.
const LOST: i32 = 5;

/// Follows the calls of others.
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
    player: Guid,
    channel: Channel,
    /// Is where a note went, as far as it could be read.
    direction: Option<i32>,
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

    /// Adds the events since the last time.
    pub(super) fn read(&mut self, look: &Look, facts: &mut Facts) -> Result<()> {
        if !self.events.is_empty() {
            let owners = owners(look.sbox, &look.objects.map, look.samples)?;
            for event in self.events.drain(..) {
                // Whoever left has no player any more.
                let Some(player) = owners.iter().position(|owner| *owner == event.player) else {
                    continue;
                };
                let value = match event.channel {
                    Channel::Note => {
                        // The players were read again since then, in case the garbage collector moved them.
                        let direction = event.direction.or_else(|| direction(look, event.player));
                        direction.unwrap_or(LOST)
                    }
                    _ => 0,
                };
                let ago = event.at.elapsed().as_millis() as u32;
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
            let channel = match text(look.sbox, call.name.into())?.as_str() {
                "BroadcastInputSound" => Channel::Note,
                "BroadcastRankUpFX" => Channel::RankUp,
                "TakePhotoFx" => Channel::PhotoTaken,
                _ => continue,
            };
            let is_note = channel == Channel::Note;
            events.push(Event {
                player: call.caller,
                channel,
                // The next note replaces it, so this can't wait for the capture.
                direction: is_note.then(|| direction(look, call.caller)).flatten(),
                at,
            });
        }
        // All of them stay new when one can't be read.
        self.events.append(&mut events);
        self.known = Some(calls);
        Ok(())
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
