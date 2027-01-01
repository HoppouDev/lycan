//! Lets particles follow the shown moment, which may stop, go back or jump.

use std::collections::HashSet;
use std::mem::{Discriminant, discriminant, take};
use std::time::Duration;

use bevy::prelude::*;
use bevy_hanabi::{
    CompiledParticleEffect, EffectProperties, EffectSimulation, EffectSimulationTime, SpawnPoint,
    SpawnPoints,
};

use super::{GENERATION, Sort};
use crate::map::sprites::effects::{EffectKind, Effects};

/// Is the longest step after which particles go on instead of beginning again.
const JUMP: Duration = Duration::from_millis(250);

/// Tells an effect from all others.
type Key = (Discriminant<EffectKind>, u32, Duration);

/// Remembers which particles are on the graphics card.
#[derive(Debug, Default)]
pub(in crate::map) struct Followed {
    /// Is the moment that they show.
    last: Option<Duration>,
    known: HashSet<Key>,
    /// Changes with each jump, after which no older particle counts.
    generation: u32,
}

impl Followed {
    /// Goes on to the moment of some effects, and returns how long that takes and which particles are new.
    fn go_to(&mut self, effects: &Effects) -> (Duration, Vec<(Sort, SpawnPoint)>) {
        let last = self.last.filter(|last| {
            (*last..=*last + JUMP).contains(&effects.now) && !effects.all.is_empty()
        });
        if last.is_none() {
            self.known.clear();
            self.generation = self.generation.wrapping_add(1);
        }
        self.last = (!effects.all.is_empty()).then_some(effects.now);
        let step = last.map_or(Duration::ZERO, |last| effects.now - last);
        let known = take(&mut self.known);
        let mut born = Vec::new();
        for effect in &effects.all {
            let key = (discriminant(&effect.kind), effect.seed, effect.begin);
            let from = last.filter(|_| known.contains(&key));
            let from = from.map(|last| seconds(effect.begin, last));
            let to = seconds(effect.begin, effects.now);
            born.extend(effect.births(from, to).into_iter().map(|birth| {
                // New particles also go on by this step right away.
                let age = to - birth.at - step.as_secs_f32();
                (birth.sort, SpawnPoint { age, ..birth.point })
            }));
            self.known.insert(key);
        }
        (step, born)
    }
}

/// Returns how many seconds are between two times, which is below 0 if the second one is earlier.
fn seconds(from: Duration, to: Duration) -> f32 {
    match to.checked_sub(from) {
        Some(later) => later.as_secs_f32(),
        None => -(from - to).as_secs_f32(),
    }
}

/// Stops the clock of all particles, which only [`follow`] moves on.
pub(in crate::map) fn stop_clock(mut clock: ResMut<Time<EffectSimulation>>) {
    clock.pause();
}

/// Lets particles begin and move up to the shown moment.
pub(in crate::map) fn follow(
    effects: Res<Effects>,
    mut followed: Local<Followed>,
    mut clock: ResMut<Time<EffectSimulation>>,
    mut sorts: Query<(
        &Sort,
        &CompiledParticleEffect,
        &mut SpawnPoints,
        &mut EffectProperties,
        &mut Visibility,
    )>,
) {
    for (.., mut points, _, _) in &mut sorts {
        if !points.0.is_empty() {
            points.0.clear();
        }
    }
    let is_ready = sorts.iter().all(|(_, compiled, ..)| compiled.is_ready());
    if !is_ready {
        // All of them begin once the graphics card can move them, and not only those that come later.
        followed.last = None;
    } else if !effects.is_changed() && followed.last.is_some_and(|last| last == effects.now) {
        return;
    }
    let shown = match effects.all.is_empty() {
        true => Visibility::Hidden,
        false => Visibility::Inherited,
    };
    for (.., mut visibility) in &mut sorts {
        visibility.set_if_neq(shown);
    }
    if !is_ready {
        return;
    }
    let (step, born) = followed.go_to(&effects);
    clock.advance_by(step);
    for (sort, _, mut points, mut properties, _) in &mut sorts {
        let own = born.iter().filter(|(of, _)| of == sort);
        points.0.extend(own.map(|(_, point)| *point));
        properties.set(GENERATION, followed.generation.into());
    }
}

#[cfg(test)]
mod tests {
    use bevy::math::Affine3A;

    use super::*;
    use crate::map::sprites::effects::Effect;

    /// Returns a splash that began after 1000 s, at a later moment.
    fn splash(millis: u64) -> Effects {
        let begin = Duration::from_secs(1000);
        Effects {
            all: vec![Effect {
                kind: EffectKind::Splash,
                place: Affine3A::IDENTITY,
                begin,
                seed: 1,
            }],
            now: begin + Duration::from_millis(millis),
        }
    }

    #[test]
    fn particles_only_begin_once_while_playing() {
        let mut followed = Followed::default();
        let (step, born) = followed.go_to(&splash(0));
        assert!(step.is_zero() && born.len() == 6);
        let generation = followed.generation;
        let (step, born) = followed.go_to(&splash(40));
        assert_eq!((step, born), (Duration::from_millis(40), Vec::new()));
        assert_eq!(followed.generation, generation);
    }

    #[test]
    fn effects_wait_until_they_can_be_drawn() {
        let mut app = App::new();
        app.insert_resource(splash(40))
            .init_resource::<Time<EffectSimulation>>()
            .add_systems(Update, follow);
        // Nobody compiles this one, so it never gets ready.
        let waiting = (
            Sort::Ring,
            CompiledParticleEffect::default(),
            SpawnPoints::default(),
            EffectProperties::default(),
            Visibility::Hidden,
        );
        let sort = app.world_mut().spawn(waiting).id();
        app.update();
        assert!(app.world().get::<SpawnPoints>(sort).unwrap().0.is_empty());
        // Hanabi only prepares what is shown.
        let shown = app.world().get::<Visibility>(sort);
        assert_eq!(shown, Some(&Visibility::Inherited));
    }

    #[test]
    fn a_pause_adds_nothing() {
        let mut followed = Followed::default();
        followed.go_to(&splash(40));
        assert_eq!(followed.go_to(&splash(40)), (Duration::ZERO, Vec::new()));
    }

    #[test]
    fn going_back_or_far_ahead_starts_over() {
        let mut followed = Followed::default();
        for (millis, count) in [(300, 6), (100, 6), (400, 6), (2400, 0)] {
            let generation = followed.generation;
            let (step, born) = followed.go_to(&splash(millis));
            assert_eq!((step, born.len()), (Duration::ZERO, count), "{millis} ms");
            assert_ne!(followed.generation, generation);
            assert!(
                born.iter()
                    .all(|(_, point)| point.age == millis as f32 / 1e3)
            );
        }
    }

    #[test]
    fn new_particles_are_as_old_as_their_effect_after_the_step_of_the_frame() {
        let mut followed = Followed::default();
        let mut effects = splash(5);
        effects.all.insert(
            0,
            Effect {
                kind: EffectKind::Waiting,
                begin: Duration::from_secs(999),
                ..effects.all[0]
            },
        );
        let splash = effects.all.pop().unwrap();
        followed.go_to(&effects);
        effects.all.push(splash);
        effects.now += Duration::from_millis(20);
        let (step, born) = followed.go_to(&effects);
        assert_eq!((step.as_millis(), born.len()), (20, 6));
        assert!(born.iter().all(|(_, one)| (one.age - 0.005).abs() < 1e-6));
    }
}
