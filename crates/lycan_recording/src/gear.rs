//! Tells what somebody does with their fishing rod.

use std::sync::Arc;

use crate::change::Channel;

/// Is a part of what somebody has for fishing, or does with it, from now on.
#[derive(Clone, Debug, PartialEq)]
pub enum Gear {
    /// Is the kind of their rod, such as `upgrades.rod_1`.
    Rod(Arc<str>),
}

impl Gear {
    /// Reads the value of a channel that refers to these texts, unless it is about something else.
    pub fn read(channel: Channel, value: [u32; 3], texts: &[Arc<str>]) -> Option<Self> {
        let text = |line: u32| texts.get(line as usize).cloned();
        match channel {
            Channel::RodSkin => Some(Gear::Rod(text(value[0])?)),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_reads_what_is_about_fishing() {
        let texts = ["".into(), "upgrades.rod_1".into()];
        let read = |channel, value| Gear::read(channel, value, &texts);
        let rod = Gear::Rod("upgrades.rod_1".into());
        assert_eq!(read(Channel::RodSkin, [1, 0, 0]), Some(rod));
        assert_eq!(
            read(Channel::RodSkin, [2, 0, 0]),
            None,
            "there is no such text"
        );
        assert_eq!(read(Channel::Outfit, [1, 0, 0]), None);
    }
}
