//! Knows whom the user chose.

use std::collections::BTreeSet;

use bevy::prelude::*;
use lycan_recording::PlayerId;
use lycan_render::colors::{Rgb, color};

use crate::settings::Settings;

/// Marks the player who recorded, as the interface does.
pub(crate) const BLUE: Rgb = [142, 203, 255];
/// Marks whoever is chosen, as the interface does.
pub(crate) const CORAL: Rgb = [255, 144, 104];
/// Is for everyone else.
pub(crate) const WHITE: Rgb = [241, 243, 247];

/// Tells what a click on someone does with those who were chosen before.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Selection {
    /// Chooses only this person.
    Replace,
    /// Chooses this person as well, or not any more.
    Toggle,
}

/// Says whom the user chose.
#[derive(Debug, Default, Resource)]
pub(crate) struct Chosen {
    players: BTreeSet<PlayerId>,
    /// Is the one who was chosen last.
    last: Option<PlayerId>,
}

impl Chosen {
    /// Chooses only this person.
    pub(crate) fn pick(&mut self, player: PlayerId) {
        self.players = BTreeSet::from([player]);
        self.last = Some(player);
    }

    /// Chooses someone in addition to others.
    pub(crate) fn add(&mut self, player: PlayerId) {
        self.players.insert(player);
        self.last = Some(player);
    }

    /// Chooses someone in addition to others, or stops doing so.
    fn toggle(&mut self, player: PlayerId) {
        if self.players.remove(&player) {
            self.last = self.last.filter(|last| *last != player);
            self.last = self.last.or(self.players.last().copied());
        } else {
            self.add(player);
        }
    }

    /// Chooses what a click on someone asks for.
    ///
    /// Once nobody is chosen any more, nothing follows or filters them.
    pub(crate) fn click(
        &mut self,
        player: PlayerId,
        selection: Selection,
        settings: &mut Settings,
    ) {
        match selection {
            Selection::Toggle => self.toggle(player),
            Selection::Replace => self.pick(player),
        }
        if self.last.is_none() {
            settings.let_go();
        }
    }

    pub(crate) fn contains(&self, player: PlayerId) -> bool {
        self.players.contains(&player)
    }

    /// Returns whom the camera can follow.
    pub(crate) fn last(&self) -> Option<PlayerId> {
        self.last
    }

    pub(crate) fn players(&self) -> impl Iterator<Item = PlayerId> {
        self.players.iter().copied()
    }

    /// Returns the color of someone.
    pub(crate) fn color(&self, player: PlayerId) -> Color {
        match player {
            _ if self.contains(player) => color(CORAL),
            PlayerId::YOU => color(BLUE),
            _ => color(WHITE),
        }
    }
}

#[cfg(test)]
mod tests {

    use super::*;
    use crate::settings::Viewpoint;

    #[test]
    fn the_last_choice_is_someone_who_is_still_chosen() {
        let mut chosen = Chosen::default();
        chosen.pick(7.into());
        chosen.pick(3.into());
        chosen.add(5.into());
        chosen.add(9.into());
        assert_eq!(
            chosen.players().collect::<Vec<_>>(),
            [3, 5, 9].map(PlayerId::from)
        );
        assert_eq!(chosen.last(), Some(9.into()));
        chosen.toggle(3.into());
        assert_eq!(chosen.last(), Some(9.into()));
        chosen.toggle(9.into());
        assert_eq!(chosen.last(), Some(5.into()));
        let mut settings = Settings {
            viewpoint: Viewpoint::Follow,
            only_chosen: true,
            ..default()
        };
        chosen.click(5.into(), Selection::Toggle, &mut settings);
        assert_eq!(chosen.last(), None);
        assert_eq!(settings.viewpoint, Viewpoint::Free);
        assert!(!settings.only_chosen);
        assert_eq!(chosen.players().count(), 0);
    }
}
