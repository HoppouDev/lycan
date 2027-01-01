//! Shows ducks, bees and snails where a recording has them, and plays what they do there.
//!
//! Older recordings only have their places, from which most of it can be guessed.

use std::sync::Arc;
use std::time::Duration;

use bevy::camera::visibility::{NoFrustumCulling, RenderLayers};
use bevy::math::Affine3A;
use bevy::platform::hash::FixedHasher;
use bevy::prelude::*;
use lycan_map::{Actor, Animations, Reach, Species, Value};
use lycan_recording::motion::{Motion, Setting};
use lycan_render::{Cast, Character, Effect, EffectKind, Land, Rig};
use std::hash::BuildHasher;

use super::act::{BEFORE, time, value};
use super::keepers::is_inside;
use super::reel::{Reel, Span};
use super::wake::{on_map, turn_on_map};
use crate::playback::{Playback, everyone_in};
use crate::recording::{Motions, Opened, Something, Who};
use crate::view::{VIEW_LAYER, View};

/// Is how far apart the two looks are that say how fast an animal is, as the oldest recordings have them.
const APART: Duration = Duration::from_millis(250);
/// Is how long a snail still hides after the last one left.
const SHY: Duration = Duration::from_secs(1);
/// Is how often a duck looks somewhere else, in seconds.
const GLANCE: f32 = 1.15;
/// Are the signals of ducks with how many seconds pass between two of them on average.
const TRICKS: [(&str, f32); 4] = [
    ("action_flap", 75.0),
    ("action_dip", 150.0),
    ("action_flip", 1350.0),
    (WAG, 15.0),
];
/// Is the signal that ducks also give on land.
const WAG: &str = "action_add_tail_shake";

/// Is an animal of a recording.
#[derive(Component, Debug)]
#[require(Reel)]
pub(crate) struct Animal {
    name: Arc<str>,
    habits: Habits,
}

/// Is what an animal does now.
#[derive(Debug, Default)]
struct Habits {
    /// Says whether a duck is in the water or a bee sits.
    rests: bool,
    /// Is the time since 1970 at which somebody was near a snail for the last time.
    shied: Option<Duration>,
    /// Are the splashes of a duck that got into the water.
    splashes: Vec<Effect>,
}

/// Has everything that says what animals do.
#[derive(Clone, Copy)]
struct Nature<'a> {
    opened: &'a Opened,
    motions: &'a Motions,
    land: &'a Land,
}

impl Animal {
    /// Returns the splashes that it made until a time since 1970.
    pub(super) fn effects(&self, now: Duration) -> impl Iterator<Item = Effect> {
        let splashes = self.habits.splashes.iter().copied();
        splashes.filter(move |splash| splash.begin <= now)
    }
}

/// Returns the species of a recorded thing, unless it is no animal.
fn species(name: &str) -> Option<Species> {
    match name.split_once(' ')?.0 {
        "duck" => Some(Species::Duck),
        "bee" => Some(Species::Bee),
        "snail" => Some(Species::Snail),
        _ => None,
    }
}

/// Puts all animals where they are at the shown moment, and lets them do what they did.
pub(crate) fn roam(
    mut commands: Commands,
    playback: Res<Playback>,
    opened: Option<Res<Opened>>,
    (cast, land, view): (
        Res<Cast>,
        Res<Land>,
        Query<&Transform, (With<View>, Without<Animal>)>,
    ),
    mut animals: Query<(
        Entity,
        &mut Animal,
        &mut Reel,
        &mut Transform,
        &mut Character,
        Option<Ref<Rig>>,
    )>,
) {
    let Some(opened) = opened else {
        for (entity, ..) in &animals {
            commands.entity(entity).despawn();
        }
        return;
    };
    let motions = opened.motions();
    let nature = Nature {
        opened: &opened,
        motions: &motions,
        land: &land,
    };
    let now = opened.begin.since_epoch() + playback.moment;
    let there = motions.things.at(now);
    let mut there: Vec<Something> = there.filter(|one| species(&one.name).is_some()).collect();
    for (entity, animal, _, mut place, ..) in &mut animals {
        let Some(found) = there.iter().position(|one| one.name == animal.name) else {
            commands.entity(entity).despawn();
            continue;
        };
        place.set_if_neq(standing(&there.swap_remove(found)));
    }
    let camera = view.single().ok();
    animals
        .par_iter_mut()
        .for_each(|(_, mut animal, mut reel, place, mut character, rig)| {
            let (Some(rig), Some(animations)) = (rig, cast.animations(character.species)) else {
                return;
            };
            if rig.is_added() {
                *reel = Reel::default();
            }
            if camera.is_some_and(|camera| reel.rests(place.translation, camera.translation)) {
                return;
            }
            let species = character.species;
            let Animal { name, habits } = &mut *animal;
            reel.go_to(now, animations, |actor, span| {
                habits.go_on(name, species, span, nature, actor, animations);
            });
            if species == Species::Bee {
                let outfit = format!("wings_landed={}", u8::from(habits.rests));
                if character.outfit != outfit {
                    character.outfit = outfit;
                }
            }
        });
    for new in there {
        let species = species(&new.name).unwrap_or_default();
        commands.spawn((
            standing(&new),
            Animal {
                name: new.name,
                habits: Habits::default(),
            },
            Character {
                species,
                ..default()
            },
            RenderLayers::layer(VIEW_LAYER),
            NoFrustumCulling,
        ));
    }
}

/// Returns where the figure of something is.
fn standing(something: &Something) -> Transform {
    Transform::from_translation(something.place).with_rotation(something.turn)
}

impl Habits {
    /// Gives an animal everything that it follows in a step.
    fn go_on(
        &mut self,
        name: &Arc<str>,
        species: Species,
        span: Span,
        nature: Nature,
        actor: &mut Actor,
        animations: &Animations,
    ) {
        if span.is_first {
            *self = Habits::default();
        }
        let start = span.to.saturating_sub(BEFORE);
        self.splashes.retain(|splash| splash.begin >= start);
        let who = Who::Thing(Arc::clone(name));
        let moves = if nature.motions.knows(who.clone()) {
            let first = span.is_first.then(|| {
                let values = nature.motions.at(who.clone(), time(span.from));
                values.into_iter().map(|motion| (span.from, motion))
            });
            let between = nature.motions.between(who, time(span.from), time(span.to));
            let between = between.iter();
            let between = between.map(|(at, motion)| (at.since_epoch(), motion.clone()));
            first.into_iter().flatten().chain(between).collect()
        } else {
            self.guess(name, species, span, nature)
        };
        for (at, motion) in moves {
            self.note(name, &motion, at, span, nature);
            match motion {
                Motion::Value { name, value: new } => actor.set(animations, &name, value(new)),
                Motion::Signal { name, value, .. } => {
                    let value = value.map_or(Value::Flag(true), Value::Name);
                    actor.signal(animations, &name, value);
                }
                // Animals turn as a whole.
                Motion::Tilt { .. } | Motion::Limb { .. } | Motion::Hips(_) => {}
            }
        }
    }

    /// Notes what something that happened at a time since 1970 changes around an animal.
    fn note(&mut self, name: &Arc<str>, motion: &Motion, at: Duration, span: Span, nature: Nature) {
        let Motion::Value {
            value: Setting::Text(state),
            ..
        } = motion
        else {
            return;
        };
        let rests = matches!(&**state, "water" | "LANDED");
        let begins = rests && !self.rests;
        self.rests = rests;
        // Nobody knows when it did that if it was before all of this.
        let is_known = !(span.is_first && at == span.from);
        if begins && is_known && &**state == "water" {
            self.splashes.extend(splash(name, at, nature));
        }
    }

    /// Guesses what an animal does at the end of a step from where it is.
    fn guess(
        &mut self,
        name: &Arc<str>,
        species: Species,
        span: Span,
        nature: Nature,
    ) -> Vec<(Duration, Motion)> {
        let spot = |at| nature.spot(name, at);
        let Some((place, turn)) = spot(span.to) else {
            return Vec::new();
        };
        let before = spot(span.to.saturating_sub(APART)).unwrap_or((place, turn));
        let speed = place.distance(before.0) / APART.as_secs_f32();
        let number = |name: &str, number| Motion::Value {
            name: name.into(),
            value: Setting::Number(number),
        };
        let state = |name: &str, state: &str| Motion::Value {
            name: name.into(),
            value: Setting::Text(state.into()),
        };
        let found = match species {
            Species::Duck => {
                let in_water = nature.is_in_water(place);
                let (left, ..) = (before.1.inverse() * turn).to_euler(EulerRot::ZYX);
                let left = left.to_degrees() / APART.as_secs_f32();
                let glance = (span.to.as_secs_f64() / f64::from(GLANCE)) as u64;
                let mut found = vec![
                    state("bird_state", if in_water { "water" } else { "land" }),
                    number(
                        "move_speed",
                        match in_water {
                            true => f32::from(u8::from(speed > 5.0)),
                            false => speed,
                        },
                    ),
                    number("steer", (-left / 45.0).clamp(-1.0, 1.0)),
                    number("idle_look_x", chance((name, "x", glance)) * 2.0 - 1.0),
                    number("idle_look_y", -chance((name, "y", glance))),
                ];
                let tricks = TRICKS.iter();
                let tricks = tricks.filter(|(trick, _)| in_water || *trick == WAG);
                let tricks = tricks.filter(|(trick, every)| does(name, trick, *every, span));
                found.extend(tricks.map(|(trick, _)| Motion::Signal {
                    name: (*trick).into(),
                    value: None,
                    ago: Duration::ZERO,
                }));
                found
            }
            Species::Bee => {
                let earlier = spot(span.to.saturating_sub(APART * 2)).unwrap_or(before);
                let gaps = [place.distance(before.0), before.0.distance(earlier.0)];
                let flies = gaps.iter().any(|gap| gap / APART.as_secs_f32() > 2.0);
                vec![state("bee_state", if flies { "FLYING" } else { "LANDED" })]
            }
            Species::Snail => {
                if nature.has_people(place + turn * vec3(53.25, 0.0, 25.74), span.to) {
                    self.shied = Some(span.to);
                }
                let hides = self.shied.is_some_and(|at| span.to <= at + SHY);
                vec![number("hiding", f32::from(u8::from(hides)))]
            }
            Species::Mouse | Species::Hamster | Species::Rat | Species::Cat => Vec::new(),
        };
        found.into_iter().map(|motion| (span.to, motion)).collect()
    }
}

impl Nature<'_> {
    /// Returns where something is at a time since 1970, in inches with z up.
    fn spot(&self, name: &str, at: Duration) -> Option<(Vec3, Quat)> {
        let (place, turn) = self.motions.things.find(name, at)?;
        Some((on_map(place), turn_on_map(turn)))
    }

    /// Returns whether there is water above a place in inches with z up.
    fn is_in_water(&self, place: Vec3) -> bool {
        let height = self.land.water(lycan_recording::place(place));
        height.is_some_and(|height| height > lycan_recording::place(place).y)
    }

    /// Returns whether anybody is so near to a place that a snail hides, at a time since 1970.
    fn has_people(&self, place: Vec3, at: Duration) -> bool {
        let area = Reach {
            ends: [place; 2],
            radius: 32.0,
        };
        let moment = at.saturating_sub(self.opened.begin.since_epoch());
        let people = everyone_in(self.opened, self.motions, moment);
        people.iter().any(|one| is_inside(&area, on_map(one.place)))
    }
}

/// Returns the splash of a duck that gets into the water at a time since 1970.
fn splash(name: &str, at: Duration, nature: Nature) -> Option<Effect> {
    let (place, turn) = nature.spot(name, at)?;
    let (before, _) = nature
        .spot(name, at.saturating_sub(APART))
        .unwrap_or((place, turn));
    let (yaw, ..) = turn.to_euler(EulerRot::ZYX);
    let velocity = (place - before).with_z(0.0) / APART.as_secs_f32();
    Some(Effect {
        kind: EffectKind::DuckSplash { velocity },
        place: Affine3A::from_rotation_translation(Quat::from_rotation_z(yaw), place),
        begin: at,
        seed: hash((name, at.as_millis())) as u32,
    })
}

/// Returns whether an animal does something in a step that it does every so many seconds on average.
fn does(name: &str, trick: &str, every: f32, span: Span) -> bool {
    let every = f64::from(every);
    let turn = |at: Duration| (at.as_secs_f64() / every) as u64;
    (turn(span.from)..=turn(span.to)).any(|turn| {
        let at = (turn as f64 + f64::from(chance((name, trick, turn)))) * every;
        span.from.as_secs_f64() < at && at <= span.to.as_secs_f64()
    })
}

/// Returns a number from 0 to 1 that is always the same for the same input.
pub(super) fn chance(input: impl std::hash::Hash) -> f32 {
    (hash(input) >> 40) as f32 / (1_u32 << 24) as f32
}

pub(super) fn hash(input: impl std::hash::Hash) -> u64 {
    FixedHasher.hash_one(input)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use lycan_recording::samples::recording;
    use lycan_recording::{METERS, MapId, PlayerId, UnixTime};

    use super::*;

    /// Is when the recording starts, in milliseconds.
    const BEGIN: u64 = 1_798_000_000_000;

    fn time(millis: u64) -> Duration {
        Duration::from_millis(BEGIN + millis)
    }

    /// Returns a recording of 20 seconds with someone who stands 53 inches to the east until 10 seconds.
    fn open() -> Opened {
        let places: Vec<_> = (0..80)
            .map(|i| {
                let east = if i < 40 { 53.0 } else { 300.0 };
                [(0, Vec3::X * east * METERS)]
            })
            .collect();
        let captures = (0..).zip(&places);
        let captures: Vec<_> = captures
            .map(|(i, places)| (BEGIN + i * 250, 0, &places[..]))
            .collect();
        let recording = Arc::new(recording(&captures));
        Opened::new(PathBuf::new(), recording, MapId::default()).unwrap()
    }

    /// Returns motions with an animal that is at places in meters, one for each quarter of a second.
    fn motions(name: &str, places: impl IntoIterator<Item = Vec3>) -> Motions {
        let mut motions = Motions::default();
        for (i, place) in (0..).zip(places) {
            let at = UnixTime::from_millis(BEGIN + i * 250);
            motions.things.add(&name.into(), at, place, Quat::IDENTITY);
        }
        motions
    }

    /// Plays up to a moment in milliseconds, and returns what an animal does then.
    fn play(name: &str, opened: &Opened, motions: &Motions, land: &Land, until: u64) -> Habits {
        let nature = Nature {
            opened,
            motions,
            land,
        };
        let animations = Animations::sample(&[]);
        let mut actor = Actor::new(&animations);
        let mut habits = Habits::default();
        for at in (0..until).step_by(50) {
            let span = Span {
                from: time(at),
                to: time(at + 50),
                is_first: at == 0,
            };
            let species = species(name).unwrap();
            let name = name.into();
            habits.go_on(&name, species, span, nature, &mut actor, &animations);
        }
        habits
    }

    #[test]
    fn only_animals_have_a_species() {
        assert_eq!(species("duck 3f2a91c0"), Some(Species::Duck));
        assert_eq!(species("snail 3f2a91c0"), Some(Species::Snail));
        assert_eq!(species("SwingSeat 3f2a91c0"), None);
        assert_eq!(species("duck"), None);
    }

    #[test]
    fn an_animal_is_there_as_long_as_it_is_recorded() {
        let opened = open();
        *opened.motions() = motions("bee 1", vec![Vec3::Y; 20]);
        let mut app = App::new();
        app.insert_resource(opened)
            .init_resource::<Playback>()
            .init_resource::<Cast>()
            .init_resource::<Land>()
            .add_systems(Update, roam);
        let mut count = |millis| {
            app.world_mut().resource_mut::<Playback>().moment = Duration::from_millis(millis);
            app.update();
            let world = app.world_mut();
            let mut all = world.query::<(&Animal, &Transform)>();
            let all = all.iter(world);
            all.filter(|(_, place)| place.translation == Vec3::Y)
                .count()
        };
        assert_eq!([count(1000), count(2000), count(9000)], [1, 1, 0]);
    }

    #[test]
    fn a_bee_folds_its_wings_when_it_sits() {
        let opened = open();
        let places = (0..60).map(|i| Vec3::X * 0.2 * i.min(20) as f32);
        let motions = motions("bee 1", places);
        let rests = |until| play("bee 1", &opened, &motions, &Land::default(), until).rests;
        assert!(!rests(4_000));
        assert!(!rests(5_200), "it only sat down");
        assert!(rests(6_000));
    }

    #[test]
    fn a_snail_hides_from_people() {
        let opened = open();
        let motions = motions("snail 1", vec![Vec3::ZERO; 80]);
        let nature = Nature {
            opened: &opened,
            motions: &motions,
            land: &Land::default(),
        };
        let mut habits = Habits::default();
        let mut hides = |at| {
            let span = Span {
                from: time(at - 50),
                to: time(at),
                is_first: false,
            };
            let found = habits.guess(&"snail 1".into(), Species::Snail, span, nature);
            matches!(
                &found[..],
                [(_, Motion::Value { value: Setting::Number(number), .. })] if *number == 1.0
            )
        };
        assert!(hides(9_700));
        assert!(hides(10_600), "not at once");
        assert!(!hides(12_000));
    }

    #[test]
    fn a_duck_swims_where_there_is_water() {
        let opened = open();
        let land = Land::of(&[]).with_water(0.5);
        // It jumps down to the water after 2 seconds.
        let places = (0..60).map(|i| vec3(i as f32 * 0.1, if i < 8 { 1.0 } else { 0.0 }, 0.0));
        let motions = motions("duck 1", places);
        let dry = play("duck 1", &opened, &motions, &land, 1_500);
        assert!(!dry.rests && dry.splashes.is_empty());
        let wet = play("duck 1", &opened, &motions, &land, 4_000);
        assert!(wet.rests);
        let [splash] = &wet.splashes[..] else {
            panic!("{:?} is not one splash", wet.splashes);
        };
        let EffectKind::DuckSplash { velocity } = splash.kind else {
            panic!("{splash:?} is none of a duck");
        };
        assert!((velocity.x - 0.4 / METERS).abs() < 0.1, "{velocity}");
    }

    #[test]
    fn recorded_values_win_over_guesses() {
        let opened = open();
        let mut motions = motions("bee 1", vec![Vec3::ZERO; 80]);
        let who = Who::Thing("bee 1".into());
        for (at, state) in [(0, "FLYING"), (3_000, "LANDED"), (5_000, "FLYING")] {
            let value = Setting::Text(state.into());
            let name = "bee_state".into();
            let at = UnixTime::from_millis(BEGIN + at);
            motions.add(who.clone(), at, vec![Motion::Value { name, value }]);
        }
        let rests = |until| play("bee 1", &opened, &motions, &Land::default(), until).rests;
        assert_eq!(
            [rests(2_000), rests(4_000), rests(6_000)],
            [false, true, false]
        );
        assert!(!motions.knows(PlayerId::YOU));
    }

    #[test]
    fn a_duck_does_its_tricks_as_often_as_it_should() {
        let step = Duration::from_millis(100);
        let spans = (0..75_000).map(|i| Span {
            from: time(0) + step * i,
            to: time(0) + step * (i + 1),
            is_first: false,
        });
        let count = spans
            .filter(|span| does("duck 1", "action_flap", 75.0, *span))
            .count();
        assert!((99..=101).contains(&count), "{count} times");
    }
}
