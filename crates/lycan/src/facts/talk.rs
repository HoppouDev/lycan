//! Notices what people write in the chat and which gestures they make.
//!
//! The game keeps both until the next ones come, so only what is different from the last look is new.

use std::collections::HashMap;

use lycan_recording::change::Channel;
use mat::Ptr64;

use super::hooked::Source;
use super::{Facts, Look, stored};
use crate::error::Result;
use crate::game::{entries, text};
use crate::objects::Object;
use crate::types::guid::Guid;

/// Has the numbers of a wave, a nod and a shake of the head.
pub(super) const GESTURES: [i32; 3] = [2, 7, 8];

/// Follows what people say.
#[derive(Debug, Default)]
pub(super) struct Talk {
    /// Has what each player said last, by the id of their component.
    known: HashMap<Guid, Said>,
}

/// Is what the game still has of what a player said.
#[derive(Clone, Copy, Debug, Default)]
struct Said {
    /// Is the number of their last action, once there was one.
    action: Option<i32>,
    /// Counts the messages above them.
    messages: i32,
    /// Counts the changes of these messages, each of which adds one or removes all.
    changes: i32,
}

impl Talk {
    /// Adds what is new since the last look, without the gestures when hooks tell them.
    pub(super) fn read(&mut self, look: &Look, facts: &mut Facts, source: Source) -> Result<()> {
        look.each(|player, mouse| {
            let animation = look.follow(mouse, "PlayerAnimationController")?;
            let model = look.follow(&animation, "PlayerModel")?;
            let [action] = stored::read(look, &model, ["action"])?;
            let list = messages(look, mouse)?;
            let count = |field| list.as_ref().map_or(Ok(0), |list| list.get(field));
            let now = Said {
                action,
                messages: count("_size")?,
                changes: count("_version")?,
            };
            let id: Guid = mouse.get("_id._a")?;
            // Nobody knows when the first ones came, so they are not new.
            let before = self.known.get(&id).copied().unwrap_or(now);
            let mut new = Vec::new();
            if let Some(list) = list {
                let all: Vec<Ptr64> = entries(look.sbox, list.get("_items")?, now.messages)?;
                let old = all.len().saturating_sub(now.messages_since(before));
                for message in &all[old..] {
                    new.push(text(look.sbox, (*message).into())?);
                }
            }
            // Everything stays new until all of it was read.
            self.known.insert(id, now);
            if source == Source::Traces
                && let Some(gesture) = now.gesture_since(before)
            {
                facts.add(Some(player), Channel::Gesture, [gesture.into()]);
            }
            for message in new {
                facts.add(Some(player), Channel::Chat, [message.into()]);
            }
            Ok(())
        })
    }
}

impl Said {
    /// Returns the gesture that came after `before`, unless it is the same one again.
    fn gesture_since(self, before: Said) -> Option<i32> {
        let action = self.action.filter(|_| self.action != before.action)?;
        GESTURES.contains(&action).then_some(action)
    }

    /// Returns how many of the messages came after `before`, which are the last ones.
    fn messages_since(self, before: Said) -> usize {
        let added = self.messages - before.messages;
        // The first message after a pause removes the ones before it.
        let new = match self.changes.wrapping_sub(before.changes) == added {
            true => added,
            false => self.messages,
        };
        new.try_into().unwrap_or_default()
    }
}

/// Returns the list of messages above a player, which only exists once they wrote something.
fn messages(look: &Look, mouse: &Object) -> Result<Option<Object>> {
    let bubble = look.follow(mouse, "DialogueController")?;
    let set: Ptr64 = bubble.get("currentSet")?;
    if set.is_null() {
        return Ok(None);
    }
    look.follow(&look.read(set)?, "Blocks").map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_messages_since_the_last_look_are_new() {
        let new = |before: (i32, i32), now: (i32, i32)| {
            let [before, now] = [before, now].map(|(messages, changes)| Said {
                messages,
                changes,
                ..Said::default()
            });
            now.messages_since(before)
        };
        assert_eq!(new((0, 0), (0, 0)), 0);
        assert_eq!(new((0, 0), (1, 1)), 1);
        assert_eq!(new((1, 1), (3, 3)), 2);
        // The list was emptied and got as many messages as before.
        assert_eq!(new((1, 1), (1, 3)), 1);
        assert_eq!(new((3, 9), (2, 12)), 2);
        assert_eq!(new((3, 9), (0, 10)), 0);
    }

    #[test]
    fn a_gesture_is_new_when_the_last_action_was_another() {
        let new = |before, now| {
            let [before, now] = [before, now].map(|action| Said {
                action,
                ..Said::default()
            });
            now.gesture_since(before)
        };
        assert_eq!(new(None, Some(2)), Some(2));
        assert_eq!(new(Some(4), Some(7)), Some(7));
        assert_eq!(new(Some(2), Some(2)), None);
        assert_eq!(new(Some(2), Some(4)), None);
        assert_eq!(new(None, None), None);
    }
}
