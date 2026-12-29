//! Knows who is there at the shown moment.

use std::sync::Arc;
use std::time::Duration;

use bevy::prelude::*;
use lycan_recording::PlayerId;

use crate::playback::{Playback, Someone, everyone, trails};
use crate::recording::Opened;

/// Has everyone who is there at the shown moment.
#[derive(Debug, Default, PartialEq, Resource)]
pub(crate) struct Crowd {
    people: Vec<Someone>,
    /// Has what each of them wears.
    outfits: Vec<Arc<str>>,
    /// Has the way that each of them took.
    trails: Vec<Vec<Vec3>>,
}

impl Crowd {
    pub(crate) fn people(&self) -> &[Someone] {
        &self.people
    }

    /// Returns everyone with what they wear.
    pub(crate) fn dressed(&self) -> impl Iterator<Item = (&Someone, &str)> {
        self.people
            .iter()
            .zip(self.outfits.iter().map(|outfit| &**outfit))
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
        let outfit = |someone: &Someone| opened.outfit(someone.player, playback.moment);
        let outfits = people.iter().map(outfit).collect();
        let trails = trails(&opened, playback.moment, &people);
        // Time goes on all the time, but the view only has to change when someone moves or dresses.
        crowd.set_if_neq(Crowd {
            people,
            outfits,
            trails,
        });
    }
}

#[cfg(test)]
mod tests {
    use lycan_recording::samples::recording;
    use lycan_recording::{MapId, UnixTime};

    use super::*;
    use crate::recording::Outfits;
    use crate::recording::live::samples::live;

    #[test]
    fn nobody_is_there_without_a_recording() {
        let mut app = App::new();
        let someone = Someone {
            player: PlayerId::from(3),
            place: Vec3::ZERO,
            yaw: 0.0,
            tilt: Vec2::ZERO,
        };
        app.init_resource::<Playback>()
            .insert_resource(Crowd {
                people: vec![someone],
                outfits: vec![Arc::default()],
                trails: vec![Vec::new()],
            })
            .add_systems(Update, look);
        app.update();
        assert_eq!(*app.world().resource::<Crowd>(), Crowd::default());
    }

    #[test]
    fn someone_who_stands_still_can_change_clothes() {
        let recording = Arc::new(recording(&[(1000, 0, &[(0, Vec3::ZERO)])]));
        let mut outfits = Outfits::default();
        let mut app = App::new();
        app.init_resource::<Playback>()
            .init_resource::<Crowd>()
            .add_systems(Update, look);
        for outfit in ["top=sleeve", "top=dress"] {
            outfits.add(PlayerId::YOU, UnixTime::from_millis(1000), outfit);
            let (recording, outfits) = (Arc::clone(&recording), outfits.clone());
            let opened = Opened::follow(recording, MapId::default(), live(&[]), outfits);
            app.insert_resource(opened.unwrap());
            app.update();
            let crowd = app.world().resource::<Crowd>();
            assert_eq!(crowd.outfits, [Arc::from(outfit)]);
        }
    }
}
