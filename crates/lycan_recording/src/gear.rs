//! Tells what somebody does with their fishing rod.

use std::sync::Arc;

use glam::Vec3;

use crate::change::Channel;

/// Is a part of what somebody has for fishing, or does with it, from now on.
#[derive(Clone, Debug, PartialEq)]
pub enum Gear {
    /// Is the kind of their rod, such as `upgrades.rod_1`.
    Rod(Arc<str>),
    /// Is the kind of their bobber, such as `upgrades.bobber_1`.
    BobberSkin(Arc<str>),
    /// Says whether their bobber is away from the rod.
    IsOut(bool),
    /// Is where the bobber is, in inches with z up, which only counts while it is away.
    Bobber(Vec3),
}

/// Is the first stage of fishing in which the bobber flies, while there was only aiming before.
const CASTING: u32 = 2;

impl Gear {
    /// Reads the value of a channel that refers to these texts, unless it is about something else.
    pub fn read(channel: Channel, value: [u32; 3], texts: &[Arc<str>]) -> Option<Self> {
        let text = |line: u32| texts.get(line as usize).cloned();
        match channel {
            Channel::RodSkin => Some(Gear::Rod(text(value[0])?)),
            Channel::BobberSkin => Some(Gear::BobberSkin(text(value[0])?)),
            Channel::Stage => Some(Gear::IsOut(value[0] >= CASTING)),
            Channel::Bobber => {
                let place = value.map(|number| number.cast_signed() as f32);
                Some(Gear::Bobber(place.into()))
            }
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
        let below = [7, 5_u32.wrapping_neg(), 0];
        let place = Gear::Bobber(Vec3::new(7.0, -5.0, 0.0));
        assert_eq!(read(Channel::Bobber, below), Some(place));
        for (stage, is_out) in [(0, false), (1, false), (2, true), (4, true)] {
            let gear = read(Channel::Stage, [stage, 0, 0]);
            assert_eq!(gear, Some(Gear::IsOut(is_out)));
        }
        assert_eq!(read(Channel::Outfit, [1, 0, 0]), None);
    }
}
