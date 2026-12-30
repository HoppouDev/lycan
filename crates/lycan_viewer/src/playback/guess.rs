//! Guesses how people move from their places, for recordings that know nothing else.

use std::time::Duration;

use bevy::math::{Vec3, Vec3Swizzles};
use lycan_recording::METERS;
use lycan_recording::steps::JUMP;

/// Is how far apart the places are from which this guesses.
pub(crate) const APART: Duration = Duration::from_millis(100);

/// Is how far below a straight line through the air someone falls in this time, in inches.
const FALL: f32 = 4.0;
/// Is the same for someone who already goes down, because a slope that gets steeper bends their way too.
const DOWNHILL_FALL: f32 = 6.0;
/// Is how far someone comes down in this time who is still in the air, unless they go forward faster.
const DOWN: f32 = 15.0;
/// Is how deep one has to be below the water to start swimming, in inches.
pub(crate) const DEEP: f32 = 30.0;
/// Is above which depth one stops swimming again.
pub(crate) const SHALLOW: f32 = 20.0;
/// Is the speed at which someone swims with all their strength, in inches per second.
const SWIMMING: f32 = 100.0;

/// Is how someone seems to move.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Guess {
    /// Is along the ground, in inches per second.
    speed: f32,
    is_in_air: bool,
    is_swimming: bool,
    /// Says whether they jump at this moment.
    has_jumped: bool,
    /// Says whether they come down at this moment.
    has_landed: bool,
}

impl Guess {
    /// Guesses how someone goes on, from where they were [`APART`] ago, are and will be in the same time.
    ///
    /// All of it is in meters, also the height of the water there.
    pub(crate) fn next(self, [before, now, after]: [Vec3; 3], water: Option<f32>) -> Self {
        let has_moved = before.distance(now) > JUMP || now.distance(after) > JUMP;
        if has_moved {
            // Whoever was put somewhere else did not run there.
            return Guess::default();
        }
        let way = (after - before).xz().length() / METERS;
        let bend = (before.y + after.y - 2.0 * now.y) / METERS;
        let rise = (after.y - now.y) / METERS;
        let depth = water.map_or(0.0, |water| (water - now.y) / METERS);
        let is_swimming = depth >= if self.is_swimming { SHALLOW } else { DEEP };
        let least = if rise > 0.0 { FALL } else { DOWNHILL_FALL };
        // Whoever slides down goes farther forward than down.
        let drops = rise < -DOWN && -rise > way / 2.0;
        let is_falling = bend < -least || self.is_in_air && drops;
        let is_in_air = is_falling && !is_swimming;
        Guess {
            speed: way / (2.0 * APART.as_secs_f32()),
            is_in_air,
            is_swimming,
            has_jumped: is_in_air && !self.is_in_air && rise > 0.0,
            has_landed: self.is_in_air && !is_in_air && !is_swimming,
        }
    }

    /// Returns the values that animations follow, with their names in the game.
    pub(crate) fn values(self) -> [(&'static str, f32); 4] {
        let number = |is_so: bool| f32::from(u8::from(is_so));
        [
            ("move_speed", self.speed),
            ("input_magnitude", (self.speed / SWIMMING).min(1.0)),
            ("on_ground", number(!self.is_in_air && !self.is_swimming)),
            ("in_water", number(self.is_swimming)),
        ]
    }

    /// Returns the names of the signals that animations get now.
    pub(crate) fn signals(self) -> impl Iterator<Item = &'static str> {
        let signals = [("jump", self.has_jumped), ("land", self.has_landed)];
        signals
            .into_iter()
            .filter(|(_, is_on)| *is_on)
            .map(|(name, _)| name)
    }
}

#[cfg(test)]
mod tests {
    use bevy::math::vec3;

    use super::*;

    /// Guesses all the way along places in inches with y up, and returns the guess at every hundredth of a second.
    fn follow(place: impl Fn(f32) -> Vec3, seconds: f32, water: Option<f32>) -> Vec<Guess> {
        let water = water.map(|water| water * METERS);
        let apart = APART.as_secs_f32();
        let mut guess = Guess::default();
        let count = (seconds * 100.0) as i32;
        let steps = (0..count).map(|step| {
            let now = step as f32 / 100.0;
            let places = [now - apart, now, now + apart].map(|time| place(time) * METERS);
            guess = guess.next(places, water);
            guess
        });
        steps.collect()
    }

    #[test]
    fn a_way_along_the_ground_has_a_speed_and_no_jump() {
        // It also goes down a slope, which is no fall.
        let way = follow(|time| vec3(200.0, -80.0, 0.0) * time, 1.0, None);
        for guess in way {
            assert!((guess.speed - 200.0).abs() < 0.1, "{guess:?}");
            assert!(!guess.is_in_air, "{guess:?}");
            assert_eq!(guess.signals().count(), 0);
        }
    }

    #[test]
    fn a_fast_slide_down_a_slope_ends_a_fall() {
        // The slope gets steeper at once, which looks like a fall at first.
        let height = |time: f32| -(time * 200.0) - (time - 0.5).max(0.0) * 150.0;
        let way = follow(|time| vec3(time * 500.0, height(time), 0.0), 1.5, None);
        let falls = way.iter().filter(|guess| guess.is_in_air).count();
        assert!(falls < 20, "falls for {falls} hundredths of a second");
        assert!(!way[100].is_in_air);
    }

    #[test]
    fn a_jump_is_noticed_once_and_ends_on_the_ground() {
        let height = |time: f32| {
            let time = time - 0.5;
            (300.0 * time - 400.0 * time * time).max(0.0)
        };
        let way = follow(|time| Vec3::Y * height(time), 2.0, None);
        let at = |name| {
            let steps = way.iter().enumerate();
            let on = steps.filter(|(_, guess)| guess.signals().any(|signal| signal == name));
            on.map(|(step, _)| step).collect::<Vec<_>>()
        };
        let (jumps, lands) = (at("jump"), at("land"));
        assert_eq!((jumps.len(), lands.len()), (1, 1));
        assert!((50..62).contains(&jumps[0]), "jumped at {jumps:?}");
        assert!((113..=126).contains(&lands[0]), "landed at {lands:?}");
    }

    #[test]
    fn whoever_is_deep_in_the_water_swims_until_it_is_shallow() {
        let way = follow(|time| Vec3::Y * (time * 40.0 - 40.0), 1.0, Some(0.0));
        let swims: Vec<bool> = way.iter().map(|guess| guess.is_swimming).collect();
        assert!(swims[0] && swims[40] && !swims[60]);
        let still = Guess::default().next([Vec3::Y * -25.0 * METERS; 3], Some(0.0));
        assert!(!still.is_swimming);
        assert_eq!(still.values()[2], ("on_ground", 1.0));
    }

    #[test]
    fn nobody_runs_to_where_they_were_put() {
        let far = Vec3::X * 2.0 * JUMP;
        let guess = Guess::default().next([Vec3::ZERO, far, far], None);
        assert_eq!(guess, Guess::default());
    }
}
