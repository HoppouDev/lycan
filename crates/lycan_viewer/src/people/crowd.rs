//! Knows who is there at the shown moment.

use std::time::Duration;

use bevy::prelude::*;
use lycan_recording::PlayerId;

use crate::playback::{Playback, Someone, everyone, trails};
use crate::recording::Opened;

/// Has everyone who is there at the shown moment.
#[derive(Debug, Default, PartialEq, Resource)]
pub(crate) struct Crowd {
    people: Vec<Someone>,
    /// Has the way that each of them took.
    trails: Vec<Vec<Vec3>>,
}

impl Crowd {
    pub(crate) fn people(&self) -> &[Someone] {
        &self.people
    }

    /// Returns the way that each of them took.
    pub(crate) fn trails(&self) -> &[Vec<Vec3>] {
        &self.trails
    }

    pub(crate) fn find(&self, player: PlayerId) -> Option<&Someone> {
        self.people.iter().find(|someone| someone.player == player)
    }
}

/// Finds out who is there when the moment or the recording changed.
pub(crate) fn look(
    playback: Res<Playback>,
    opened: Option<Res<Opened>>,
    mut crowd: ResMut<Crowd>,
    mut last: Local<Option<Duration>>,
) {
    let Some(opened) = opened else {
        crowd.set_if_neq(Crowd::default());
        return;
    };
    if opened.is_changed() || *last != Some(playback.moment) {
        *last = Some(playback.moment);
        let people = everyone(&opened, playback.moment);
        let trails = trails(&opened, playback.moment, &people);
        // Time goes on all the time, but the view only has to change when someone moves.
        crowd.set_if_neq(Crowd { people, trails });
    }
}

#[cfg(test)]
mod tests {

    use super::*;

    #[test]
    fn nobody_is_there_without_a_recording() {
        let mut app = App::new();
        let someone = Someone {
            player: PlayerId::from(3),
            place: Vec3::ZERO,
            yaw: 0.0,
        };
        app.init_resource::<Playback>()
            .insert_resource(Crowd {
                people: vec![someone],
                trails: vec![Vec::new()],
            })
            .add_systems(Update, look);
        app.update();
        assert_eq!(*app.world().resource::<Crowd>(), Crowd::default());
    }
}
