//! Shows launchers and rockets, which fly and burst the same way each time that a moment is shown.

use std::sync::Arc;
use std::time::Duration;

use bevy::math::Affine3A;
use bevy::prelude::*;
use lycan_recording::UnixTime;
use lycan_recording::motion::{Motion, Setting};
use lycan_render::{Cast, Effect, EffectKind, Rocket, Skeleton, Thing};

use super::Figure;
use super::act::time;
use super::animals::hash;
use super::gear::seen_from;
use super::wake::{on_map, turn_on_map};
use crate::playback::Playback;
use crate::recording::{Motions, Opened, Stay, Who};
use crate::settings::Settings;

/// Is the time of one part of a trail in milliseconds.
const PART: u64 = 50;
/// Is for how long anything of a rocket can be seen after it was there last.
const AFTER: Duration = Duration::from_secs(3);
/// Is how long after the last look at a rocket it bursts, which is the middle between two looks.
const LATER: Duration = Duration::from_millis(25);
/// Is how long a rocket stands still that has burst, which is longer than any of them does in the air.
const STILL: Duration = Duration::from_millis(200);

/// Is a launcher that is shown.
#[derive(Component, Debug)]
pub(crate) struct Launcher;

/// Puts all launchers where they are at the shown moment, most of them into a hand.
pub(crate) fn hold(
    mut commands: Commands,
    playback: Res<Playback>,
    (opened, settings, cast): (Option<Res<Opened>>, Res<Settings>, Res<Cast>),
    launchers: Query<Entity, With<Launcher>>,
    figures: Query<&Skeleton, With<Figure>>,
    mut known: Query<&mut Transform>,
) {
    let mut places = Vec::new();
    if let Some(opened) = opened.filter(|_| settings.has_people) {
        let motions = opened.motions();
        let now = opened.begin.since_epoch() + playback.moment;
        for (name, place) in launchers_at(&motions, now) {
            let (is_held, size) = state(&motions, name, now);
            // Shortcut: whoever is nearest holds it, record the holder if that is ever somebody else.
            let hand = cast.grip().filter(|_| is_held).and_then(|grip| {
                let hands = figures.iter().filter_map(|body| {
                    let hand = body.on_map(grip.hand)?;
                    let hand = Affine3A::from_rotation_translation(hand.turn, hand.place);
                    Some(hand * grip.launcher)
                });
                let away = |hand: &Affine3A| hand.translation.distance(place.translation);
                let nearest = hands.min_by(|one, other| away(one).total_cmp(&away(other)))?;
                /// Is how far someone can move between two looks, in inches.
                const FAR: f32 = 60.0;
                (away(&nearest) < FAR).then_some(nearest)
            });
            let place = hand.unwrap_or(place) * Affine3A::from_scale(Vec3::splat(size));
            places.push(seen_from(&Transform::IDENTITY, place));
        }
    }
    // All of them look the same, so any of them can be anywhere.
    let mut old = launchers.iter();
    for place in places {
        match old.next() {
            Some(launcher) => {
                if let Ok(mut known) = known.get_mut(launcher) {
                    known.set_if_neq(place);
                }
            }
            None => {
                let thing = Thing(lycan_map::Thing::LAUNCHER.into());
                commands.spawn((Launcher, thing, place));
            }
        }
    }
    for launcher in old {
        commands.entity(launcher).despawn();
    }
}

/// Returns everything that launchers and rockets leave in the air at a time since 1970.
pub(super) fn effects(motions: &Motions, now: Duration) -> Vec<Effect> {
    let mut found = Vec::new();
    for stay in motions.things.during(now.saturating_sub(AFTER), now) {
        if is_launcher(stay.name) {
            burn(motions, stay, now, &mut found);
        } else if let Some(rocket) = rocket(motions, stay.name) {
            fly(motions, stay, rocket, now, &mut found);
        }
    }
    found.retain(|effect| {
        let end = effect.begin + Duration::from_secs_f32(effect.kind.lasts());
        effect.begin <= now && now < end
    });
    found
}

/// Adds the sparks of a launcher until its rocket starts, and the light of that start.
fn burn(motions: &Motions, stay: Stay, now: Duration, found: &mut Vec<Effect>) {
    let start = launch(motions, stay.name);
    let end = start.unwrap_or(stay.end).min(stay.end);
    for [from, to] in parts(stay.begin, end) {
        // Older sparks are gone, and a launcher can be held for hours.
        if to + Duration::from_secs(1) < now || from > now {
            continue;
        }
        if let Some((place, way)) = part(motions, stay.name, from, to) {
            found.push(effect(stay.name, EffectKind::Sparks { way }, place, from));
        }
    }
    let place = start.and_then(|start| Some((place(motions, stay.name, start)?, start)));
    found.extend(place.map(|(place, start)| effect(stay.name, EffectKind::Launch, place, start)));
}

/// Adds the trail of a rocket and its explosion, which is half a look after it was seen last or came to rest.
fn fly(motions: &Motions, stay: Stay, rocket: Rocket, now: Duration, found: &mut Vec<Effect>) {
    // The game never removes those for a new rank, so there are more and more of them.
    let rests = motions.things.rests(stay.name).unwrap_or(stay.end);
    let has_landed = stay.end.saturating_sub(rests) >= STILL;
    let end = if has_landed { rests } else { stay.end };
    // One that never moved burst before anybody saw it.
    if end + AFTER < now || has_landed && rests == stay.begin {
        return;
    }
    let mut far = 0.0;
    let mut last = Vec3::ZERO;
    for [from, to] in parts(stay.begin, end) {
        if from > now {
            return;
        }
        let Some((place, way)) = part(motions, stay.name, from, to) else {
            continue;
        };
        let kind = EffectKind::Trail {
            rocket,
            way,
            far,
            since: (from - stay.begin).as_secs_f32(),
        };
        found.push(effect(stay.name, kind, place, from));
        far += way.length();
        last = way / (to - from).as_secs_f32();
    }
    if has_landed {
        last = Vec3::ZERO;
    }
    let burst = place(motions, stay.name, end).filter(|_| stay.is_over || has_landed);
    found.extend(burst.map(|burst| {
        let ahead = Affine3A::from_translation(last * LATER.as_secs_f32());
        let kind = EffectKind::Explosion { rocket };
        effect(stay.name, kind, ahead * burst, end + LATER)
    }));
}

/// Returns the parts of a time since 1970, whose borders are the same whenever it is looked at.
fn parts(begin: Duration, end: Duration) -> impl Iterator<Item = [Duration; 2]> {
    let part = |at: Duration| at.as_millis() as u64 / PART;
    let border = move |number: u64| Duration::from_millis(number * PART).clamp(begin, end);
    let all = part(begin)..=part(end);
    all.map(move |number| [border(number), border(number + 1)])
        .filter(|[from, to]| from < to)
}

/// Returns where something is at the begin of a part, and how far it goes in all of it.
fn part(motions: &Motions, name: &str, from: Duration, to: Duration) -> Option<(Affine3A, Vec3)> {
    let begin = place(motions, name, from)?;
    let end = place(motions, name, to)?;
    Some((begin, (end.translation - begin.translation).into()))
}

/// Returns where something is at a time since 1970, in inches with z up.
fn place(motions: &Motions, name: &str, at: Duration) -> Option<Affine3A> {
    let (place, turn) = motions.things.find(name, at)?;
    let turn = turn_on_map(turn);
    Some(Affine3A::from_rotation_translation(turn, on_map(place)))
}

fn effect(name: &str, kind: EffectKind, place: Affine3A, begin: Duration) -> Effect {
    Effect {
        kind,
        place,
        begin,
        seed: hash((name, begin.as_millis())) as u32,
    }
}

fn is_launcher(name: &str) -> bool {
    name.starts_with(lycan_map::Thing::LAUNCHER)
}

/// Returns which rocket has a name, if it is one.
fn rocket(motions: &Motions, name: &Arc<str>) -> Option<Rocket> {
    if name.starts_with("MainFirework ") {
        return Some(Rocket::Rank);
    }
    if name.starts_with("Firework ") {
        return Some(Rocket::Raid);
    }
    if !name.starts_with("firework_launched ") {
        return None;
    }
    let mut color = Vec3::ONE;
    for (_, motion) in motions.between(
        Who::Thing(Arc::clone(name)),
        UnixTime::default(),
        UnixTime::MAX,
    ) {
        if let Motion::Value {
            name,
            value: Setting::Number(part),
        } = motion
        {
            match &**name {
                "red" => color.x = *part,
                "green" => color.y = *part,
                "blue" => color.z = *part,
                _ => {}
            }
        }
    }
    Some(Rocket::Player { color })
}

/// Returns all launchers that are there at a time since 1970.
fn launchers_at(motions: &Motions, now: Duration) -> Vec<(&Arc<str>, Affine3A)> {
    let all = motions.things.during(now, now);
    let all = all.filter(|stay| is_launcher(stay.name));
    all.filter_map(|stay| Some((stay.name, place(motions, stay.name, now)?)))
        .collect()
}

/// Returns whether somebody has a launcher in their hand, and how large it is.
fn state(motions: &Motions, name: &Arc<str>, now: Duration) -> (bool, f32) {
    let (mut is_held, mut size) = (false, 1.0);
    let who = Who::Thing(Arc::clone(name));
    for (_, motion) in motions.between(who, UnixTime::default(), time(now)) {
        match motion {
            Motion::Value {
                value: Setting::Text(state),
                ..
            } => is_held = matches!(&**state, "HELD" | "AIMING" | "PLACING"),
            Motion::Value {
                name,
                value: Setting::Number(number),
            } if **name == *"size" => size = number.max(0.001),
            _ => {}
        }
    }
    (is_held, size)
}

/// Returns the time since 1970 at which the rocket of a launcher starts.
fn launch(motions: &Motions, name: &Arc<str>) -> Option<Duration> {
    let who = Who::Thing(Arc::clone(name));
    let all = motions.between(who, UnixTime::default(), UnixTime::MAX);
    let start = all.iter().find(|(_, motion)| match motion {
        Motion::Value {
            value: Setting::Text(state),
            ..
        } => **state == *"LAUNCHED",
        _ => false,
    });
    start.map(|(at, _)| at.since_epoch())
}

#[cfg(test)]
mod tests {
    use lycan_recording::METERS;

    use super::*;

    /// Is when everything starts, in milliseconds since 1970.
    const BEGIN: u64 = 1_798_795_200_000;

    fn at(millis: u64) -> Duration {
        Duration::from_millis(BEGIN + millis)
    }

    /// Returns a launcher whose rocket starts after 2 seconds, and flies 100 inches up in each look for 1.5 seconds.
    fn show(rocket: &str) -> Motions {
        let mut motions = Motions::default();
        let launcher: Arc<str> = "firework_launcher 1".into();
        let rocket: Arc<str> = rocket.into();
        for look in 0..120 {
            let now = UnixTime::from_millis(BEGIN + look * 50);
            motions
                .things
                .add(&launcher, now, Vec3::ZERO, Quat::IDENTITY);
            if (40..70).contains(&look) {
                let high = Vec3::Y * (look - 40) as f32 * 100.0 * METERS;
                motions.things.add(&rocket, now, high, Quat::IDENTITY);
            }
        }
        for (millis, state) in [(0, "HELD"), (1000, "PLACED"), (2000, "LAUNCHED")] {
            let value = Motion::Value {
                name: "state".into(),
                value: Setting::Text(state.into()),
            };
            let at = UnixTime::from_millis(BEGIN + millis);
            motions.add(Who::Thing(Arc::clone(&launcher)), at, vec![value]);
        }
        let blue = Motion::Value {
            name: "blue".into(),
            value: Setting::Number(24.0),
        };
        motions.add(
            Who::Thing(rocket),
            UnixTime::from_millis(BEGIN + 2000),
            vec![blue],
        );
        motions
    }

    const PLAYER: &str = "firework_launched 2";

    #[test]
    fn sparks_end_with_the_launch() {
        let motions = show(PLAYER);
        let sparks = |millis| {
            let all = effects(&motions, at(millis)).into_iter();
            all.filter(|one| matches!(one.kind, EffectKind::Sparks { .. }))
                .count()
        };
        assert!(sparks(1500) >= 16 && sparks(2100) > 0);
        assert_eq!(sparks(2900), 0);
        let is_launch = |one: &Effect| one.kind == EffectKind::Launch;
        assert!(effects(&motions, at(2100)).iter().any(is_launch));
        assert!(!effects(&motions, at(1900)).iter().any(is_launch));
    }

    #[test]
    fn a_rocket_bursts_where_its_way_leads() {
        let motions = show(PLAYER);
        let burst = |millis| {
            let all = effects(&motions, at(millis)).into_iter();
            all.filter(|one| matches!(one.kind, EffectKind::Explosion { .. }))
                .collect::<Vec<_>>()
        };
        assert!(burst(3470).is_empty());
        let [burst] = burst(3500)[..] else {
            panic!("there should be one explosion");
        };
        assert_eq!(burst.begin, at(3475));
        let high = burst.place.translation.z;
        assert!((high - 2950.0).abs() < 1.0, "it is {high} inches high");
        let color = vec3(1.0, 1.0, 24.0);
        let rocket = Rocket::Player { color };
        assert_eq!(burst.kind, EffectKind::Explosion { rocket });
    }

    #[test]
    fn a_trail_has_no_gaps_and_is_the_same_after_a_jump() {
        let motions = show(PLAYER);
        let mut trail: Vec<_> = effects(&motions, at(3400))
            .into_iter()
            .filter_map(|one| match one.kind {
                EffectKind::Trail { way, far, .. } => Some((one, way, far)),
                _ => None,
            })
            .collect();
        trail.sort_by_key(|(one, ..)| one.begin);
        assert!(trail.len() > 25);
        for pair in trail.windows(2) {
            let [(one, way, far), (next, _, after)] = pair else {
                unreachable!("windows have two");
            };
            let end = Vec3::from(one.place.translation) + *way;
            assert!(end.distance(next.place.translation.into()) < 0.1);
            assert!((far + way.length() - after).abs() < 0.1);
        }
        let later = effects(&motions, at(3450));
        let kept = trail.iter().filter(|(one, ..)| later.contains(one));
        assert!(kept.count() + 1 >= trail.len());
    }

    /// Returns a rocket for a new rank that flies 50 inches up for a second, and then stays there for this many looks.
    fn rank(looks: u64) -> Motions {
        let mut motions = Motions::default();
        for look in 0..20 + looks {
            // Nobody looks for a while after it landed.
            let pause = if look < 40 { 0 } else { 5000 };
            let now = UnixTime::from_millis(BEGIN + look * 50 + pause);
            let high = Vec3::Y * look.min(20) as f32 * 2.5 * METERS;
            let name = "MainFirework 1".into();
            motions.things.add(&name, now, high, Quat::IDENTITY);
        }
        motions
    }

    #[test]
    fn a_rocket_that_stays_bursts_once_where_it_came_to_rest() {
        let motions = rank(2000);
        let bursts = |millis| {
            let all = effects(&motions, at(millis)).into_iter();
            all.filter(|one| matches!(one.kind, EffectKind::Explosion { .. }))
                .collect::<Vec<_>>()
        };
        assert!(bursts(1000).is_empty());
        let [burst] = bursts(1100)[..] else {
            panic!("there should be one explosion");
        };
        assert_eq!(burst.begin, at(1025));
        let high = burst.place.translation.z;
        assert!((high - 50.0).abs() < 0.1, "it is {high} inches high");
        // It is still there, but nothing of it can be seen any more.
        assert!(motions.things.find("MainFirework 1", at(60_000)).is_some());
        for millis in [5000, 7100, 60_000] {
            assert_eq!(effects(&motions, at(millis)), [], "after {millis} ms");
        }
    }

    #[test]
    fn a_rocket_that_was_there_from_the_start_does_not_burst() {
        let mut motions = Motions::default();
        for look in 0..100 {
            let now = UnixTime::from_millis(BEGIN + look * 50);
            let name = "MainFirework 1".into();
            motions.things.add(&name, now, Vec3::ONE, Quat::IDENTITY);
        }
        assert_eq!(effects(&motions, at(100)), []);
    }

    #[test]
    fn a_rocket_that_may_still_fly_does_not_burst() {
        let mut motions = Motions::default();
        for look in 0..10 {
            let now = UnixTime::from_millis(BEGIN + look * 50);
            let place = Vec3::Y * look as f32;
            motions
                .things
                .add(&PLAYER.into(), now, place, Quat::IDENTITY);
        }
        let all = effects(&motions, at(600));
        assert!(!all.is_empty());
        assert!(
            all.iter()
                .all(|one| matches!(one.kind, EffectKind::Trail { .. }))
        );
    }

    #[test]
    fn each_name_has_its_own_rocket() {
        let kind = |name: &str| rocket(&Motions::default(), &name.into());
        assert_eq!(kind("MainFirework 1"), Some(Rocket::Rank));
        assert_eq!(kind("Firework 1"), Some(Rocket::Raid));
        assert_eq!(kind("Firework (2) 1"), Some(Rocket::Raid));
        assert_eq!(kind("duck 1"), None);
        assert_eq!(kind("firework_launcher 1"), None);
    }
}
