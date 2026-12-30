//! Decides when what the hooks tell is enough, and takes it from the game.

use mat::{Addr, Ptr64};

use super::{Facts, Look};
use crate::error::Result;
use crate::game::{entries, text};
use crate::ring::{Event, Reader, SIGNALS};
use crate::types::dictionary::DictionaryEntry;
use crate::types::hash_set::HashSetEntry;

/// Has the names of the signals that are on or off.
const FLAGS: &str = "[package.pom.mouse_fishing!Sandbox.PlayerAnimGraph.AutoResetBools]";
/// Has the names of the signals with a value, and what they are otherwise.
const CHOICES: &str = "[package.pom.mouse_fishing!Sandbox.PlayerAnimGraph.AutoResetIds]";

/// Tells where events that are over right away come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Source {
    /// Means that this program looks for their traces in the memory of the game.
    Traces,
    /// Means that hooks tell all of them.
    Hooks,
}

/// Follows the hooks in the game, if there are any.
#[derive(Debug, Default)]
pub(super) struct Hooked {
    reader: Option<Reader>,
    /// Tells whether they know all signals of the gamemode, once that was read.
    knows_all: Option<bool>,
    is_complete: bool,
}

impl Hooked {
    /// Follows the hooks whose events are at this address.
    pub(super) fn new(ring: Addr) -> Self {
        Hooked {
            reader: Some(Reader::new(ring)),
            ..Hooked::default()
        }
    }

    pub(super) fn is_there(&self) -> bool {
        self.reader.is_some()
    }

    /// Returns where events come from, as far as the last look knows.
    pub(super) fn source(&self) -> Source {
        match self.is_complete {
            true => Source::Hooks,
            false => Source::Traces,
        }
    }

    /// Forgets everything about the gamemode, which can be another one after a pause.
    pub(super) fn pause(&mut self) {
        self.knows_all = None;
        self.is_complete = false;
        if let Some(reader) = &mut self.reader {
            reader.skip();
        }
    }

    /// Returns the events since the last look, and none as long as some could be missing.
    pub(super) fn read(&mut self, look: &Look, facts: &mut Facts) -> Result<Vec<Event>> {
        let Some(reader) = &mut self.reader else {
            return Ok(Vec::new());
        };
        if !self.is_complete {
            if self.knows_all == Some(false) || !reader.is_complete(look.sbox)? {
                return Ok(Vec::new());
            }
            let unknown = unknown(signals(look)?);
            self.knows_all = Some(unknown.is_empty());
            if !unknown.is_empty() {
                let names = unknown.join(", ");
                let broken = format!("leaving out the hooks, which don't know the signals {names}");
                facts.broken.push(broken);
                return Ok(Vec::new());
            }
            self.is_complete = true;
        }
        Ok(reader.read(look.sbox)?)
    }
}

/// Returns the signals that the hooks don't pass on.
fn unknown(mut signals: Vec<String>) -> Vec<String> {
    signals.retain(|signal| !SIGNALS.contains(&signal.as_str()));
    signals
}

/// Returns the names of all signals that the gamemode has.
fn signals(look: &Look) -> Result<Vec<String>> {
    let flags = look.at(FLAGS)?;
    let flags: Vec<HashSetEntry> =
        entries(look.sbox, flags.get("_entries")?, flags.get("_count")?)?;
    let choices = look.at(CHOICES)?;
    let choices: Vec<DictionaryEntry> =
        entries(look.sbox, choices.get("_entries")?, choices.get("_count")?)?;
    let flags = flags.into_iter().map(|flag| flag.value);
    let choices = choices
        .into_iter()
        .map(|choice| Ptr64::new(choice.key.get()));
    let names = flags.chain(choices).filter(|name| !name.is_null());
    names
        .map(|name| Ok(text(look.sbox, name.into())?))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_signals_that_no_hook_passes_on_are_unknown() {
        let signals = ["jump", "action", "backflip"].map(str::to_owned);
        assert_eq!(unknown(signals.to_vec()), ["backflip"]);
        assert!(unknown(vec!["land".to_owned()]).is_empty());
    }
}
