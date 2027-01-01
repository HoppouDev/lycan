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
    /// Is how far they are with fishing.
    Phase(Phase),
    /// Says whether a fish bites that nobody pulls at yet.
    Bites(bool),
    /// Says whether they slide and stir up dust, for which nobody needs any gear.
    Slides(bool),
    /// Says whether they fly with a dandelion, for which nobody needs any gear.
    Flies(bool),
    /// Says whether somebody tries on clothes in the shop.
    Dresses(bool),
    /// Is where the bobber is, in inches with z up, which only counts while it is away.
    Bobber(Vec3),
    /// Is what they pulled out of the water, as long as they have it.
    Catch(Option<Fish>),
    /// Is what they show to others, as long as they do.
    Shown(Option<Fish>),
}

/// Is a fish that somebody has.
#[derive(Clone, Debug, PartialEq)]
pub struct Fish {
    /// Is its kind, such as `fish_22`.
    pub kind: Arc<str>,
    /// Is its length in centimeters.
    pub length: f32,
    /// Says whether it is one of the rare ones that shine.
    pub is_shiny: bool,
}

/// Is how far somebody is with fishing.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Phase {
    /// Has the bobber at the rod, also while they aim.
    Idle,
    /// Lets the bobber fly.
    Casting,
    /// Has the bobber in the water without a fish.
    Waiting,
    /// Has a fish on the hook.
    Playing,
}

impl Gear {
    /// Reads the value of a channel that refers to these texts, unless it is about something else.
    pub fn read(channel: Channel, value: [u32; 3], texts: &[Arc<str>]) -> Option<Self> {
        let text = |line: u32| texts.get(line as usize).cloned();
        let fish = || {
            let kind = text(value[0])?;
            let length = value[1] as f32 / 100.0;
            Some((!kind.is_empty()).then_some(Fish {
                kind,
                length,
                is_shiny: value[2] == 1,
            }))
        };
        match channel {
            Channel::RodSkin => Some(Gear::Rod(text(value[0])?)),
            Channel::BobberSkin => Some(Gear::BobberSkin(text(value[0])?)),
            Channel::Stage => Some(Gear::Phase(match value[0] {
                0 | 1 => Phase::Idle,
                2 => Phase::Casting,
                3 => Phase::Waiting,
                _ => Phase::Playing,
            })),
            Channel::Slide => Some(Gear::Slides(value[0] == 1)),
            Channel::Dandelion => Some(Gear::Flies(value[0] == 1)),
            Channel::Dressing => Some(Gear::Dresses(value[0] == 2)),
            Channel::Bite => Some(Gear::Bites(value[0] == 1)),
            Channel::Bobber => {
                let place = value.map(|number| number.cast_signed() as f32);
                Some(Gear::Bobber(place.into()))
            }
            Channel::Catch => Some(Gear::Catch(fish()?)),
            Channel::ShownFish => Some(Gear::Shown(fish()?)),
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
        for (stage, known) in [
            (0, Phase::Idle),
            (1, Phase::Idle),
            (2, Phase::Casting),
            (4, Phase::Playing),
        ] {
            let gear = read(Channel::Stage, [stage, 0, 0]);
            assert_eq!(gear, Some(Gear::Phase(known)));
        }
        let fish = Fish {
            kind: "upgrades.rod_1".into(),
            length: 2.71,
            is_shiny: true,
        };
        assert_eq!(
            read(Channel::Catch, [1, 271, 1]),
            Some(Gear::Catch(Some(fish)))
        );
        assert_eq!(read(Channel::Slide, [1, 0, 0]), Some(Gear::Slides(true)));
        assert_eq!(read(Channel::Dandelion, [0; 3]), Some(Gear::Flies(false)));
        assert_eq!(
            read(Channel::Dressing, [1, 0, 0]),
            Some(Gear::Dresses(false))
        );
        assert_eq!(
            read(Channel::Dressing, [2, 0, 0]),
            Some(Gear::Dresses(true))
        );
        assert_eq!(read(Channel::Catch, [0; 3]), Some(Gear::Catch(None)));
        assert_eq!(read(Channel::ShownFish, [0; 3]), Some(Gear::Shown(None)));
        assert_eq!(read(Channel::Outfit, [1, 0, 0]), None);
    }
}
