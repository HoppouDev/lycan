//! Lets shopkeepers and the cat look at somebody.
//!
//! In the game they only react to the player at each computer, so everyone sees something else there.
//! Here they have to choose, and prefer whoever the camera follows.

use std::f32::consts::PI;
use std::time::Duration;

use bevy::camera::visibility::{NoFrustumCulling, RenderLayers};
use bevy::prelude::*;
use lycan_map::{Bone, Keeper, Pose, Reach, Species, Value};
use lycan_recording::turn::upright;
use lycan_recording::{METERS, MapId, PlayerId, UnixTime};
use lycan_render::{Cast, Character, Land, Rig};

use super::act::BEFORE;
use super::gear::curve;
use super::reel::{Reel, Span};
use super::swing::Bones;
use super::wake::on_map;
use super::{Figure, HEAD, HEIGHT};
use crate::camera::Followed;
use crate::playback::{Playback, everyone_in, someone};
use crate::recording::{Motions, Opened};
use crate::view::{VIEW_LAYER, View};

/// Is the time between two looks at who is near, which nobody crosses an area in.
const STEP: Duration = Duration::from_millis(250);
/// Is how long before a moment it starts to look at who came first after a jump there.
///
/// Shortcut: whoever came even earlier counts as first by their number, look further back if that is ever seen.
const EARLIER: Duration = Duration::from_secs(60).saturating_add(BEFORE);
/// Is how long nobody new gets the attention after somebody left, so that it does not flicker.
const PAUSE: Duration = Duration::from_secs(1);
/// Is how long a look takes from one person to the next.
const TURN: Duration = Duration::from_millis(500);
/// Is how long the cat takes to change its mood.
const CHANGE: Duration = Duration::from_millis(1300);
/// Is how near somebody has to be for the cat to look at them, as a part of how near whoever it looks at is.
const NEARER: f32 = 0.8;

/// Is the shopkeeper with this number on the map.
#[derive(Component, Debug)]
#[require(Reel)]
pub(crate) struct Attendant {
    number: usize,
    keeper: Keeper,
    gaze: Gaze,
    mood: Mood,
}

/// Remembers to whom each shopkeeper of the map paid attention.
#[derive(Debug, Default, Resource)]
pub(crate) struct Attentions {
    /// Is what is shown, by when it begins, its map, and who is followed.
    of: Option<(UnixTime, MapId, PlayerId)>,
    /// Are the times since 1970 between which everything is known.
    known: [Duration; 2],
    all: Vec<Attention>,
}

/// Says to whom a shopkeeper pays attention.
#[derive(Debug, Default)]
struct Attention {
    /// Are all who are near, and whoever came first is the first.
    inside: Vec<PlayerId>,
    /// Are all who had the attention, with the time since 1970 from which on they did.
    who: Vec<(Duration, Option<PlayerId>)>,
    /// Says whether anybody is near, with the time since 1970 from which on that is so.
    company: Vec<(Duration, bool)>,
    /// Is who is nearer to the cat than whoever it looks at, with the time since 1970 from which on they are.
    rival: Option<(Duration, PlayerId)>,
}

/// Is how much the cat is interested in who is near, which changes slowly.
#[derive(Clone, Copy, Debug, Default)]
struct Mood {
    is_close: bool,
    /// Is the time since 1970 at which this began.
    since: Duration,
    /// Are the shares of its face and of its body that are interested, as they were then.
    before: [f32; 2],
    now: [f32; 2],
}

/// Is where somebody looks, which goes over to another place slowly.
#[derive(Clone, Copy, Debug, Default)]
struct Gaze {
    who: Option<PlayerId>,
    /// Is the time since 1970 at which this began.
    since: Duration,
    /// Is how it was then.
    before: Look,
    now: Look,
}

/// Says how much somebody looks at a place on the map, which is in inches with z up.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Look {
    weight: f32,
    place: Vec3,
}

/// Has everything that says who is where.
#[derive(Clone, Copy)]
struct Room<'a> {
    opened: &'a Opened,
    motions: &'a Motions,
    keepers: &'a [Keeper],
    followed: PlayerId,
}

/// Puts all shopkeepers of a new map into it.
pub(crate) fn arrive(
    mut commands: Commands,
    land: Res<Land>,
    attendants: Query<Entity, With<Attendant>>,
    mut known: Local<Vec<Keeper>>,
) {
    if *known == land.keepers() {
        return;
    }
    *known = land.keepers().to_vec();
    for old in &attendants {
        commands.entity(old).despawn();
    }
    for (number, keeper) in known.iter().enumerate() {
        let (scale, turn, place) = keeper.place.to_scale_rotation_translation();
        commands.spawn((
            Attendant {
                number,
                keeper: *keeper,
                gaze: Gaze::default(),
                mood: Mood::default(),
            },
            Character {
                species: keeper.species,
                ..default()
            },
            // All of them are as wide as high, so the other axes change nothing.
            Transform::from_translation(lycan_recording::place(place))
                .with_rotation(upright(turn))
                .with_scale(scale),
            RenderLayers::layer(VIEW_LAYER),
            NoFrustumCulling,
        ));
    }
}

/// Lets all shopkeepers do what they do at the shown moment.
pub(crate) fn attend(
    playback: Res<Playback>,
    opened: Option<Res<Opened>>,
    (cast, land, followed): (Res<Cast>, Res<Land>, Followed),
    mut attentions: ResMut<Attentions>,
    mut attendants: Query<(&mut Attendant, &mut Reel, Ref<Rig>)>,
    (figures, bones, view): (
        Query<(&Figure, &Rig)>,
        Bones,
        Query<&GlobalTransform, With<View>>,
    ),
) {
    let Some(opened) = opened.filter(|_| !land.keepers().is_empty()) else {
        return;
    };
    let motions = opened.motions();
    let room = Room {
        opened: &opened,
        motions: &motions,
        keepers: land.keepers(),
        followed: followed.player(),
    };
    let now = opened.begin.since_epoch() + playback.moment;
    attentions.go_to(now, room);
    let players = cast.body(Species::Mouse);
    let head = players.and_then(|body| body.bones.iter().position(|bone| bone.name == "head"));
    // Bones only are where they belong at the shown moment.
    let head_now = |player: PlayerId| {
        let (_, rig) = figures.iter().find(|(figure, _)| figure.0 == player)?;
        Some(bones.on_map(*rig.bones.get(head?)?).place)
    };
    let camera = view.single().ok();
    for (mut attendant, mut reel, rig) in &mut attendants {
        let species = attendant.keeper.species;
        let parts = (cast.animations(species)).zip(cast.body(species));
        let Some((animations, body)) = parts else {
            continue;
        };
        if rig.is_added() {
            *reel = Reel::default();
        }
        let place = lycan_recording::place(attendant.keeper.place.translation.into());
        if camera.is_some_and(|camera| reel.rests(place, camera.translation())) {
            continue;
        }
        let Attendant {
            number,
            keeper,
            gaze,
            mood,
        } = &mut *attendant;
        let is_cat = species == Species::Cat;
        let eyes = cast.attachment(species, if is_cat { "eyes_origin" } else { "look" });
        reel.go_to(now, animations, |actor, span| {
            let who = attentions.who(*number, span.to);
            let head = who.and_then(|who| {
                let head = (span.to == now).then(|| head_now(who)).flatten();
                head.or_else(|| room.head(who, span.to))
            });
            gaze.follow(span, who, head);
            let eyes = eyes.map(|eyes| place_of(eyes, &body.bones, &actor.pose(animations)));
            let target = keeper.place.inverse().transform_point3(gaze.now.place);
            let way = Value::Way(target - eyes.unwrap_or_default());
            let weight = Value::Number(gaze.now.weight);
            let values = if is_cat {
                mood.follow(span, attentions.has_company(*number, span.to));
                let lean = Value::Number(mood.now[1]);
                [
                    ("lean", lean),
                    ("look_target", way),
                    ("look_weight", weight),
                ]
            } else {
                let is_active = Value::Flag(who.is_some());
                [
                    ("Active", is_active),
                    ("LookTarget", way),
                    ("LookWeight", weight),
                ]
            };
            for (name, value) in values {
                actor.set(animations, name, value);
            }
        });
        if is_cat && reel.is_new {
            let morphs = cast.morphs(species).iter();
            reel.pose.morphs = morphs.map(|name| mood.morph(name)).collect();
        }
    }
}

/// Returns how long ago the last look at who is near was, at a time since 1970.
fn past(at: Duration) -> Duration {
    let past = at.as_nanos() % STEP.as_nanos();
    Duration::from_nanos(u64::try_from(past).unwrap_or_default())
}

/// Returns where a named place on a body is in a pose, seen from the whole body.
fn place_of(named: &Bone, bones: &[Bone], pose: &Pose) -> Vec3 {
    let mut place = named.place;
    let mut above = named.parent;
    while let Some(bone) = above {
        let placed = pose.bones.get(bone).copied().unwrap_or_default();
        place = placed.place + placed.turn * place;
        above = bones[bone].parent;
    }
    place
}

impl Room<'_> {
    fn moment(&self, at: Duration) -> Duration {
        at.saturating_sub(self.opened.begin.since_epoch())
    }

    /// Returns about where the head of somebody is at a time since 1970, in inches with z up.
    fn head(&self, player: PlayerId, at: Duration) -> Option<Vec3> {
        let found = someone(self.opened, self.moment(at), player)?;
        Some(on_map(found.place + Vec3::Y * HEAD))
    }

    /// Returns whether somebody tries on clothes at a time since 1970.
    fn dresses(&self, player: PlayerId, at: Duration) -> bool {
        let kit = self.motions.gear.kit(player);
        let dresses = kit.and_then(|kit| kit.dresses.at(at));
        dresses.is_some_and(|(_, dresses)| *dresses)
    }
}

impl Attentions {
    /// Finds out who had the attention until a time since 1970.
    fn go_to(&mut self, now: Duration, room: Room) {
        let begin = room.opened.begin.since_epoch();
        let first = now.saturating_sub(BEFORE).max(begin);
        let of = Some((room.opened.begin, room.opened.map, room.followed));
        let [from, until] = self.known;
        let is_other = self.of != of || self.all.len() != room.keepers.len();
        if is_other || first < from || first > until {
            let from = now.saturating_sub(EARLIER).max(begin);
            let count = room.keepers.len();
            *self = Attentions {
                of,
                // Every start has to look at the same times.
                known: [from.saturating_sub(past(from)); 2],
                all: std::iter::repeat_with(Attention::default)
                    .take(count)
                    .collect(),
            };
        }
        while self.known[1] + STEP <= now {
            self.known[1] += STEP;
            let at = self.known[1];
            let mut people = everyone_in(room.opened, room.motions, room.moment(at));
            people.sort_unstable_by_key(|someone| someone.player);
            for (attention, keeper) in self.all.iter_mut().zip(room.keepers) {
                let near = people.iter();
                let near = near.filter(|one| is_inside(&keeper.reach, on_map(one.place)));
                let near: Vec<PlayerId> = near.map(|someone| someone.player).collect();
                let shops = |player| keeper.species == Species::Hamster && room.dresses(player, at);
                if keeper.species == Species::Cat {
                    let cat = Vec3::from(keeper.place.translation);
                    let gaps = people.iter();
                    let gaps = gaps.map(|one| (one.player, on_map(one.place).distance(cat)));
                    attention.watch(at, &gaps.collect::<Vec<_>>(), room.followed);
                } else {
                    attention.step(at, &near, room.followed, shops);
                }
                attention.note_company(at, !near.is_empty());
            }
        }
    }

    /// Returns to whom a shopkeeper pays attention at a time since 1970.
    fn who(&self, keeper: usize, at: Duration) -> Option<PlayerId> {
        latest(&self.all.get(keeper)?.who, at)?
    }

    /// Returns whether anybody is near a shopkeeper at a time since 1970.
    fn has_company(&self, keeper: usize, at: Duration) -> bool {
        let company = self.all.get(keeper).map(|attention| &attention.company);
        company.and_then(|company| latest(company, at)) == Some(true)
    }
}

/// Returns the last of some values that are there from a time since 1970 on.
fn latest<T: Copy>(values: &[(Duration, T)], at: Duration) -> Option<T> {
    let next = values.partition_point(|(since, _)| *since <= at);
    Some(values[next.checked_sub(1)?].1)
}

impl Attention {
    /// Chooses who has the attention from a time since 1970 on, from all who are near then.
    fn step(
        &mut self,
        at: Duration,
        near: &[PlayerId],
        followed: PlayerId,
        shops: impl Fn(PlayerId) -> bool,
    ) {
        self.inside.retain(|player| near.contains(player));
        for player in near {
            if !self.inside.contains(player) {
                self.inside.push(*player);
            }
        }
        let inside = &self.inside;
        let (since, now) = match self.who.last() {
            Some((since, who)) => (Some(*since), *who),
            None => (None, None),
        };
        let find =
            |is_it: &dyn Fn(PlayerId) -> bool| inside.iter().copied().find(|one| is_it(*one));
        let wanted = find(&|one| one == followed).or_else(|| find(&shops));
        let next = wanted
            .or_else(|| now.and_then(|now| find(&|one| one == now)))
            .or(inside.first().copied());
        let is_early = since.is_some_and(|since| at < since + PAUSE);
        let waits = wanted.is_none() && now.is_none() && is_early;
        if next != now && !waits {
            self.who.push((at, next));
        }
    }

    /// Chooses at whom the cat looks from a time since 1970 on, from how far everyone is away then.
    ///
    /// In the game it looks at the player at each computer, wherever they are.
    fn watch(&mut self, at: Duration, people: &[(PlayerId, f32)], followed: PlayerId) {
        let now = self.who.last().and_then(|(_, who)| *who);
        let gap = |player| {
            let found = people.iter().find(|(one, _)| Some(*one) == player);
            found.map(|(_, gap)| *gap)
        };
        let nearest = people.iter().min_by(|a, b| a.1.total_cmp(&b.1));
        let next = match (gap(Some(followed)), gap(now), nearest) {
            (Some(_), ..) => Some(followed),
            (None, Some(now_gap), Some((rival, gap))) if *gap < now_gap * NEARER => {
                let since = self.rival.filter(|(_, last)| last == rival);
                let (since, _) = *self.rival.insert(since.unwrap_or((at, *rival)));
                if at >= since + PAUSE {
                    Some(*rival)
                } else {
                    now
                }
            }
            (None, Some(_), _) => {
                self.rival = None;
                now
            }
            (None, None, nearest) => nearest.map(|(player, _)| *player),
        };
        if next != now {
            self.rival = None;
            self.who.push((at, next));
        }
    }

    /// Notes whether anybody is near from a time since 1970 on.
    fn note_company(&mut self, at: Duration, has_company: bool) {
        let last = self.company.last().map(|(_, has_company)| *has_company);
        if last != Some(has_company) {
            self.company.push((at, has_company));
        }
    }
}

impl Mood {
    /// Goes on to the end of a step, in which somebody is close or not.
    fn follow(&mut self, span: Span, is_close: bool) {
        let goal = f32::from(u8::from(is_close));
        if span.is_first {
            *self = Mood {
                is_close,
                since: Duration::ZERO,
                before: [goal; 2],
                now: [goal; 2],
            };
            return;
        }
        if is_close != self.is_close {
            *self = Mood {
                is_close,
                since: span.from,
                before: self.now,
                ..*self
            };
        }
        let share = (span.to - self.since).div_duration_f32(CHANGE).min(1.0);
        let shares = [curve(share, [0.0, 1.0], [PI, 0.0]), leaned(share)];
        for ((now, before), share) in self.now.iter_mut().zip(self.before).zip(shares) {
            *now = before.lerp(goal, share);
        }
    }

    /// Returns how far a morph of the cat is.
    ///
    /// It only opens its mouth and drools in the menu of whoever sells to it, which nobody else can see.
    fn morph(&self, name: &str) -> f32 {
        match name {
            "Eyes" => 0.4 * self.now[0],
            "Brows" => self.now[0],
            // This one hides a drop.
            "drool" => 1.0,
            _ => 0.0,
        }
    }
}

/// Returns how far the cat leaned toward somebody after a share of the time.
fn leaned(share: f32) -> f32 {
    /// Is the share of the time at which it leans the fastest.
    const WHEN: f32 = 0.196_875;
    /// Is how far and how fast it leans then.
    const FAR: f32 = 0.172_304;
    const FAST: f32 = 1.998_445;
    let rest = 1.0 - WHEN;
    if share < WHEN {
        curve(share / WHEN, [0.0, FAR], [0.0, FAST * WHEN])
    } else {
        curve((share - WHEN) / rest, [FAR, 1.0], [FAST * rest, 0.0])
    }
}

impl Gaze {
    /// Goes on to the end of a step, in which somebody has their head at this place.
    fn follow(&mut self, span: Span, who: Option<PlayerId>, head: Option<Vec3>) {
        if span.is_first {
            let now = Look {
                weight: f32::from(u8::from(head.is_some())),
                place: head.unwrap_or_default(),
            };
            *self = Gaze {
                who,
                since: Duration::ZERO,
                before: now,
                now,
            };
            return;
        }
        if who != self.who {
            self.who = who;
            self.since = span.from;
            self.before = self.now;
            // Whoever looked at nobody turns straight to the new person.
            if let (true, Some(head)) = (self.now.weight < 0.01, head) {
                self.before.place = head;
            }
        }
        let share = (span.to - self.since).div_duration_f32(TURN).min(1.0);
        let share = share * share * (3.0 - 2.0 * share);
        self.now = match head {
            Some(head) => Look {
                weight: self.before.weight.lerp(1.0, share),
                place: self.before.place.lerp(head, share),
            },
            None => Look {
                weight: self.before.weight.lerp(0.0, share),
                ..self.now
            },
        };
    }
}

/// Returns whether somebody whose feet are at a place is partly in an area, which always stands upright.
pub(super) fn is_inside(reach: &Reach, feet: Vec3) -> bool {
    let heights = reach.ends.map(|end| end.z);
    let [low, high] = [heights[0].min(heights[1]), heights[0].max(heights[1])];
    let gap = (low - feet.z - HEIGHT / METERS).max(feet.z - high).max(0.0);
    let aside = feet.truncate().distance(reach.ends[0].truncate());
    aside.hypot(gap) < reach.radius
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Arc;

    use bevy::math::Affine3A;
    use lycan_recording::gear::Gear;
    use lycan_recording::samples::recording;

    use super::*;
    use crate::people::{Chosen, Crowd};
    use crate::settings::Settings;

    /// Is when the recording starts, in milliseconds.
    const BEGIN: u64 = 1_798_000_000_100;
    const ME: PlayerId = PlayerId::YOU;

    /// Returns the player with a number.
    fn player(number: usize) -> PlayerId {
        PlayerId::new(number).unwrap()
    }

    fn time(seconds: f32) -> Duration {
        Duration::from_millis(BEGIN) + Duration::from_secs_f32(seconds)
    }

    /// Lets people be near from a second on, and returns who has the attention after all of that.
    fn attention(steps: &[(f32, &[PlayerId])], shopper: Option<PlayerId>) -> Option<PlayerId> {
        let mut attention = Attention::default();
        for (at, near) in steps {
            attention.step(time(*at), near, ME, |player| Some(player) == shopper);
        }
        attention.who.last()?.1
    }

    #[test]
    fn the_followed_person_comes_first() {
        let steps: [(f32, &[PlayerId]); 2] =
            [(0.0, &[player(1)]), (0.25, &[ME, player(1), player(2)])];
        assert_eq!(attention(&steps, Some(player(2))), Some(ME));
    }

    #[test]
    fn whoever_shops_comes_before_others() {
        let steps: [(f32, &[PlayerId]); 2] = [(0.0, &[player(1)]), (0.25, &[player(1), player(2)])];
        assert_eq!(attention(&steps, Some(player(2))), Some(player(2)));
    }

    #[test]
    fn a_keeper_stays_with_whoever_has_its_attention() {
        // The second person only was there alone.
        let steps: [(f32, &[PlayerId]); 2] = [(0.0, &[player(2)]), (9.0, &[player(1), player(2)])];
        assert_eq!(attention(&steps, None), Some(player(2)));
    }

    #[test]
    fn the_first_who_came_is_next() {
        let all = [player(3), player(1), player(2)];
        let steps: [(f32, &[PlayerId]); 4] = [
            (0.0, &all[..1]),
            (1.0, &[all[0], player(2)]),
            (2.0, &all),
            (3.0, &[player(1), player(2)]),
        ];
        assert_eq!(attention(&steps, None), Some(player(2)));
    }

    #[test]
    fn nobody_new_gets_the_attention_right_after_somebody_left() {
        let steps: [(f32, &[PlayerId]); 4] = [
            (0.0, &[player(1)]),
            (1.0, &[]),
            (1.25, &[player(2)]),
            (2.0, &[player(2)]),
        ];
        assert_eq!(attention(&steps[..3], None), None);
        assert_eq!(attention(&steps, None), Some(player(2)));
    }

    #[test]
    fn a_look_goes_over_slowly() {
        let mut gaze = Gaze::default();
        let mut go = |from: f32, to: f32, who, head| {
            let span = Span {
                from: time(from),
                to: time(to),
                is_first: from == 0.0,
            };
            gaze.follow(span, who, head);
            (gaze.now.weight, gaze.now.place.x)
        };
        let heads = [Some(Vec3::X * 10.0), Some(Vec3::X * 20.0)];
        assert_eq!(go(0.0, 0.1, None, None), (0.0, 0.0));
        assert_eq!(go(1.0, 1.25, Some(player(1)), heads[0]), (0.5, 10.0));
        assert_eq!(go(1.25, 2.0, Some(player(1)), heads[0]), (1.0, 10.0));
        assert_eq!(go(2.0, 2.25, Some(player(2)), heads[1]), (1.0, 15.0));
        assert_eq!(go(2.25, 3.0, Some(player(2)), heads[1]), (1.0, 20.0));
        assert_eq!(go(3.0, 3.25, None, None), (0.5, 20.0));
        assert_eq!(go(3.25, 4.0, None, None), (0.0, 20.0));
    }

    /// Lets people be so far away from the cat, and returns whom it looks at after all of that.
    fn watched(steps: &[(f32, &[(usize, f32)])]) -> Option<PlayerId> {
        let mut attention = Attention::default();
        for (at, people) in steps {
            let people = people.iter().map(|(one, gap)| (player(*one), *gap));
            attention.watch(time(*at), &people.collect::<Vec<_>>(), ME);
        }
        attention.who.last()?.1
    }

    #[test]
    fn the_cat_looks_at_the_nearest() {
        let steps: [(f32, &[(usize, f32)]); 5] = [
            (0.0, &[(1, 100.0), (2, 120.0)]),
            (1.0, &[(1, 100.0), (2, 90.0)]),
            (3.0, &[(1, 100.0), (2, 70.0)]),
            (3.75, &[(1, 100.0), (2, 70.0)]),
            (4.0, &[(1, 100.0), (2, 70.0)]),
        ];
        assert_eq!(watched(&steps[..1]), Some(player(1)));
        assert_eq!(watched(&steps[..4]), Some(player(1)), "not yet");
        assert_eq!(watched(&steps), Some(player(2)));
        assert_eq!(watched(&[(0.0, &[(0, 900.0), (1, 5.0)])]), Some(ME));
        assert_eq!(watched(&[(0.0, &[(1, 5.0)]), (1.0, &[])]), None);
    }

    #[test]
    fn the_cat_leans_in_when_somebody_is_close() {
        let mut mood = Mood::default();
        let mut go = |from: f32, to: f32, is_close| {
            let span = Span {
                from: time(from),
                to: time(to),
                is_first: from == 0.0,
            };
            mood.follow(span, is_close);
            mood
        };
        assert_eq!(go(0.0, 0.1, false).now, [0.0; 2]);
        let [face, lean] = go(1.0, 1.256, true).now;
        assert!((lean - 0.1723).abs() < 2e-3, "{lean}");
        assert!(face > 2.0 * lean, "{face}");
        let close = go(1.3, 2.4, true);
        assert!(close.now[1] > 0.999);
        assert!((close.morph("Eyes") - 0.4).abs() < 1e-3);
        assert_eq!([close.morph("drool"), close.morph("Mouth")], [1.0, 0.0]);
        let back = go(3.0, 3.1, false).now;
        assert!(back[0] < 1.0 && back[1] > 0.9, "{back:?}");
        assert!(go(3.1, 4.4, false).now[1] < 1e-3);
    }

    #[test]
    fn whoever_is_partly_in_the_area_is_near() {
        let reach = Reach {
            ends: [Vec3::Z * 100.0, Vec3::Z * 110.0],
            radius: 20.0,
        };
        for (feet, is_near) in [
            (vec3(19.0, 0.0, 100.0), true),
            (vec3(21.0, 0.0, 100.0), false),
            (vec3(0.0, 0.0, 9.0), true),
            (vec3(0.0, 0.0, 7.0), false),
            (vec3(0.0, 0.0, 129.0), true),
            (vec3(15.0, 0.0, 125.0), false),
        ] {
            assert_eq!(is_inside(&reach, feet), is_near, "{feet}");
        }
    }

    /// Returns two people who come near a shopkeeper after each other, and the shopkeeper.
    ///
    /// The first one is there from 20 to 120 seconds, and the second one from 100 seconds on.
    fn open() -> (Opened, Keeper) {
        let place = |is_near| {
            let east = if is_near { 1.0 } else { 90.0 };
            Vec3::X * east
        };
        let places: Vec<_> = (0..600)
            .map(|i| {
                [
                    (1, place((80..480).contains(&i))),
                    (2, place((400..).contains(&i))),
                ]
            })
            .collect();
        let captures = (0..).zip(&places);
        let captures: Vec<_> = captures
            .map(|(i, places)| (BEGIN + i * 250, 0, &places[..]))
            .collect();
        let recording = Arc::new(recording(&captures));
        let opened = Opened::new(PathBuf::new(), recording, MapId::default());
        let keeper = Keeper {
            species: Species::Hamster,
            place: Affine3A::IDENTITY,
            reach: Reach {
                ends: [Vec3::ZERO; 2],
                radius: 100.0,
            },
        };
        (opened.unwrap(), keeper)
    }

    #[test]
    fn attention_is_the_same_after_a_jump() {
        let (opened, keeper) = open();
        let mut motions = Motions::default();
        let at = UnixTime::from_millis(BEGIN + 110_000);
        motions.gear.add(player(2), at, Gear::Dresses(true));
        let room = Room {
            opened: &opened,
            motions: &motions,
            keepers: &[keeper],
            followed: ME,
        };
        let mut played = Attentions::default();
        for (at, expected) in [
            (10.0, None),
            (60.0, Some(player(1))),
            (105.0, Some(player(1))),
            (111.0, Some(player(2))),
            (140.0, Some(player(2))),
        ] {
            played.go_to(time(at), room);
            let mut jumped = Attentions::default();
            jumped.go_to(time(at), room);
            for attentions in [&played, &jumped] {
                assert_eq!(attentions.who(0, time(at)), expected, "at {at}");
            }
        }
        // Going back a little needs no new start.
        played.go_to(time(135.0), room);
        assert_eq!(played.who(0, time(105.0)), Some(player(1)));
    }

    #[test]
    fn a_keeper_sleeps_while_nobody_is_there() {
        let (opened, keeper) = open();
        let mut app = App::new();
        app.insert_resource(opened)
            .insert_resource(Land::of(&[]).with_keeper(keeper))
            .init_resource::<Playback>()
            .init_resource::<Attentions>()
            .init_resource::<Cast>()
            .init_resource::<Settings>()
            .init_resource::<Chosen>()
            .init_resource::<Crowd>()
            .add_systems(Update, (arrive, attend).chain());
        for (at, who) in [(10, None), (60, Some(player(1))), (149, Some(player(2)))] {
            app.world_mut().resource_mut::<Playback>().moment = Duration::from_secs(at);
            app.update();
            let attentions = app.world().resource::<Attentions>();
            assert_eq!(attentions.who(0, time(at as f32)), who, "at {at}");
        }
        let mut keepers = app.world_mut().query::<(&Attendant, &Character)>();
        let (_, character) = keepers.single(app.world()).unwrap();
        assert_eq!(character.species, Species::Hamster);
    }
}
