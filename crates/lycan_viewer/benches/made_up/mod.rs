//! Makes up a recording of 60 people at the pond, with clothes, motions and fishing rods.

use std::collections::BTreeMap;
use std::f32::consts::TAU;
use std::fs::File;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use glam::{Vec2, Vec3, Vec3Swizzles};
use lycan_map::Map;
use lycan_recording::change::{Change, Channel};
use lycan_recording::format::Entry;
use lycan_recording::motion::{Motion, Setting};
use lycan_recording::{Added, Captures, Look, MapId, PlayerId, UnixTime, Writer};

/// Is the map on which they are.
const MAP: &str = "puddle_pond";
/// Is how many people there are, which is as many as fit on a server.
const PEOPLE: u16 = 60;
/// Is how many of them stand close together.
const CLOSE: u16 = 26;
/// Are how far away those and all others are from the middle at most, in inches.
const NEAR: f32 = 500.0;
const FAR: f32 = 2500.0;
/// Is the middle of all of them, in inches with z up.
const MIDDLE: Vec2 = Vec2::new(6129.0, 2538.0);
/// Is the time between two captures, and how long all of them take, as in real recordings.
const BEAT: Duration = Duration::from_millis(50);
pub(crate) const LENGTH: Duration = Duration::from_secs(60);
/// Is how fast people walk, in inches per second, and how wide the circles are in which they do.
const SPEED: f32 = 225.0;
const CIRCLE: f32 = 120.0;
/// Is how far people throw their bobbers, in inches.
const CAST: f32 = 300.0;
/// Is the stage of someone who waits for a bite.
const WAITS: u32 = 3;
/// Is after how many captures someone looks somewhere else.
const GLANCES: u32 = 8;

/// Are all sorts of clothes and hair, each of which has other meshes.
const HAIR: [&str; 5] = ["hair_1", "hair_2", "hair_3", "hair_4", "hair_5"];
const TOPS: [&str; 7] = [
    "dress_1",
    "dress_2",
    "dress_3",
    "dress_4",
    "dress_fisher",
    "top_overalls",
    "top_raincoat",
];
const PANTS: [&str; 3] = ["pants_male_1", "pants_fisher", "pants_raincoat"];
const BOOTS: [&str; 3] = ["boots_1", "boots_fisher", "boots_raincoat"];
const COLORS: [&str; 4] = ["#373737", "#e8ca97", "#ce7373", "#5f442b"];

/// Is what someone does all the time.
#[derive(Clone, Copy, PartialEq)]
enum Job {
    Fishes,
    Walks,
    Sits,
}

/// Has the lines of all texts.
#[derive(Default)]
struct Texts {
    all: Vec<String>,
    lines: BTreeMap<String, u32>,
}

impl Texts {
    fn line(&mut self, text: &str) -> u32 {
        *self.lines.entry(text.to_owned()).or_insert_with(|| {
            self.all.push(text.to_owned());
            self.all.len() as u32 - 1
        })
    }
}

/// Is the ground of the map.
struct Ground(Map);

impl Ground {
    /// Returns how high the ground is at a place, or 0 where there is none.
    fn height(&self, at: Vec2) -> f32 {
        let tiles = self.0.ground.iter().flat_map(lycan_map::Ground::tiles);
        for tile in tiles {
            let places = &tile.corners().positions;
            let low = places
                .iter()
                .fold(Vec2::MAX, |low, place| low.min(place.xy()));
            let high = places
                .iter()
                .fold(Vec2::MIN, |high, place| high.max(place.xy()));
            if at.cmplt(low).any() || at.cmpgt(high).any() {
                continue;
            }
            let heights = tile.triangles().iter().filter_map(|triangle| {
                let [a, b, c] = triangle.map(|corner| places[corner as usize]);
                let (ab, ac, to) = ((b - a).xy(), (c - a).xy(), at - a.xy());
                let area = ab.perp_dot(ac);
                let (u, v) = (to.perp_dot(ac) / area, ab.perp_dot(to) / area);
                let is_inside = u >= 0.0 && v >= 0.0 && u + v <= 1.0;
                is_inside.then_some(a.z + u * (b.z - a.z) + v * (c.z - a.z))
            });
            if let Some(height) = heights.reduce(f32::max) {
                return height;
            }
        }
        0.0
    }
}

/// Is someone with the place around which they stay.
struct Person {
    player: PlayerId,
    number: u16,
    job: Job,
    home: Vec3,
    yaw: f32,
}

impl Person {
    fn new(number: u16, ground: &Ground) -> Self {
        // The golden angle spreads people evenly, however many there are.
        let angle = f32::from(number) * 2.4;
        let away = match number {
            0..CLOSE => NEAR * (f32::from(number) / f32::from(CLOSE)).sqrt(),
            _ => NEAR + (FAR - NEAR) * f32::from(number - CLOSE) / f32::from(PEOPLE - CLOSE),
        };
        let home = MIDDLE + Vec2::from_angle(angle) * away;
        let job = match number % 4 {
            0 | 1 => Job::Fishes,
            2 => Job::Walks,
            _ => Job::Sits,
        };
        Person {
            player: number.into(),
            number,
            job,
            home: home.extend(ground.height(home)),
            yaw: angle.to_degrees() % 360.0 - 180.0,
        }
    }

    /// Returns where they are after some time.
    fn entry(&self, time: Duration, ground: &Ground) -> Entry {
        if self.job != Job::Walks {
            return Entry::new(self.player, self.home, self.yaw);
        }
        let turn = time.as_secs_f32() * SPEED / CIRCLE + self.yaw.to_radians();
        let place = self.home.xy() + Vec2::from_angle(turn) * CIRCLE;
        let yaw = (turn + TAU / 4.0).to_degrees() % 360.0;
        Entry::new(self.player, place.extend(ground.height(place)), yaw)
    }

    fn outfit(&self) -> String {
        let pick =
            |from: &[&'static str], step: u16| from[usize::from(self.number / step) % from.len()];
        format!(
            "hair={} hair_color={} top={} bot={} feet={} iris=iris_1 eye=eye_1 mouth=mouth_1 eyebrow=eyebrow_1",
            pick(&HAIR, 1),
            pick(&COLORS, 2),
            pick(&TOPS, 1),
            pick(&PANTS, 1),
            pick(&BOOTS, 2),
        )
    }

    /// Returns everything that is known about them from the start on.
    fn begin(&self, texts: &mut Texts) -> Vec<Change> {
        let mut changes = Vec::new();
        let mut say = |channel, value| changes.push(Change::new(Some(self.player), channel, value));
        say(Channel::Outfit, [texts.line(&self.outfit()), 0, 0]);
        say(Channel::RodSkin, [texts.line("upgrades.rod_1"), 0, 0]);
        say(Channel::BobberSkin, [texts.line("upgrades.bobber_1"), 0, 0]);
        if self.job == Job::Fishes {
            let ahead = Vec2::from_angle(self.yaw.to_radians()) * CAST;
            let bobber = self.home + ahead.extend(-20.0);
            say(Channel::Stage, [WAITS, 0, 0]);
            say(
                Channel::Bobber,
                bobber.to_array().map(|axis| (axis as i32).cast_unsigned()),
            );
        }
        let (walks, sits) = (self.job == Job::Walks, self.job == Job::Sits);
        let number = |is_so: bool| f32::from(u8::from(is_so));
        for (name, value) in [
            ("on_ground", 1.0),
            ("item_held", number(self.job == Job::Fishes)),
            ("move_speed", number(walks) * SPEED),
            ("input_magnitude", number(walks)),
            ("sitting", number(sits)),
        ] {
            changes.push(self.set(name, Setting::Number(value), texts));
        }
        changes
    }

    /// Returns where they look from a capture on, which people change all the time.
    fn glance(&self, capture: u32, texts: &mut Texts) -> Option<Change> {
        let turn = capture + u32::from(self.number);
        let way = (turn / GLANCES * 37 % 120) as i16 - 60;
        let way = Setting::Way {
            pitch: way / 6,
            yaw: way,
        };
        turn.is_multiple_of(GLANCES)
            .then(|| self.set("look_target", way, texts))
    }

    fn set(&self, name: &str, value: Setting, texts: &mut Texts) -> Change {
        let name = Arc::from(name);
        let (channel, value) = Motion::Value { name, value }.write(|text| texts.line(text));
        Change::new(Some(self.player), channel, value)
    }
}

/// Writes the recording, unless the map is not on this computer.
pub(crate) fn write(path: &Path) -> bool {
    let Some(map) = Map::open(MAP, 1).expect("the map should be readable") else {
        return false;
    };
    let ground = Ground(map);
    let people: Vec<_> = (0..PEOPLE)
        .map(|number| Person::new(number, &ground))
        .collect();
    let names: Vec<_> = (0..PEOPLE)
        .map(|number| format!("Person {number}"))
        .collect();
    let maps = [MAP.to_owned()];
    let mut texts = Texts::default();
    let file = File::create(path).expect("the temporary folder should take files");
    let mut writer = Writer::new(file).expect("the file should be writable");
    for capture in 0..(LENGTH.as_millis() / BEAT.as_millis()) as u32 {
        let passed = BEAT * capture;
        let time = UnixTime::from_millis(1_000_000) + passed;
        let mut places = Captures::default();
        let entries = people.iter().map(|person| person.entry(passed, &ground));
        places.push(time, MapId::default(), entries);
        let mut changed = Vec::new();
        for person in &people {
            if capture == 0 {
                changed.extend(person.begin(&mut texts));
            }
            changed.extend(person.glance(capture, &mut texts));
        }
        let mut changes = Captures::default();
        changes.push(time, MapId::default(), changed.into_iter().map(Entry::from));
        let none = Captures::default();
        let look = Look {
            maps: &maps,
            places: Added {
                captures: &places,
                names: &names,
            },
            changes: Added {
                captures: &changes,
                names: &texts.all,
            },
            things: Added {
                captures: &none,
                names: &[],
            },
        };
        writer.add(look).expect("the file should be writable");
    }
    writer.finish().expect("the file should be writable");
    true
}
