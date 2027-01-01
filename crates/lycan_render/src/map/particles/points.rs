//! Works out which particles an effect has, and how each of them begins.

use std::f32::consts::TAU;
use std::iter;

use bevy::math::{Affine3A, Mat3A};
use bevy::prelude::*;
use bevy_hanabi::SpawnPoint;
use lycan_recording::METERS;

use super::Sort;
use crate::map::sprites::chance;
use crate::map::sprites::effects::{Effect, EffectKind, Rocket};

/// Is the scale of the objects for ripples and splashes in all prefabs of the game.
const SCALE: f32 = 0.772_797_6;
/// Is the color of drops that fly away from someone.
const SPLASHING: [f32; 4] = [0.795, 0.905, 1.0, 0.74];

/// Are the colors between which fireworks are, of which many are far brighter.
const YELLOW: Vec3 = vec3(0.985, 0.926, 0.0);
const ORANGE: Vec3 = vec3(1.0, 0.22, 0.0);

/// Says which star of fireworks one is, in the same order as in `looks.wesl`.
#[derive(Clone, Copy, Debug)]
enum Star {
    /// Is the light of a moment.
    Flash,
    /// Belongs to the explosion of a player's rocket.
    Large,
    /// Belongs to a smaller explosion.
    Small,
    /// Is at the tip of a rocket.
    Tip,
}

/// Is a particle that begins some seconds after its effect.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Birth {
    pub(super) at: f32,
    pub(super) sort: Sort,
    pub(super) point: SpawnPoint,
}

/// Says how splashes of one kind fly, whose pictures all are the same.
#[derive(Clone, Copy, Debug)]
struct Spray {
    count: u32,
    /// Are how wide they are at the start and in the end.
    sizes: [f32; 2],
    /// Is how fast they fly to each side at most.
    sideways: f32,
    /// Is how fast they fly up, at least and at most.
    up: [f32; 2],
    /// Is how fast they fly to anywhere else.
    anywhere: f32,
    damping: f32,
    /// Is how much faster they fall each second.
    gravity: f32,
    /// Is for how long they are there, at least and at most.
    life: [f32; 2],
    /// Is the radius of the ring on which they begin.
    ring: f32,
}

impl Spray {
    /// Is that of `splash_small.prefab`.
    const SMALL: Spray = Spray {
        count: 5,
        sizes: [7.23, 25.06],
        sideways: 10.0,
        up: [41.67, 61.86],
        anywhere: 0.0,
        damping: 0.3,
        gravity: 100.0,
        life: [0.7, 1.0],
        ring: 0.0,
    };
    /// Is that of `splash_mouse.prefab`.
    const DIVE: Spray = Spray {
        count: 10,
        sizes: [31.71, 102.89],
        sideways: 50.0,
        up: [44.85, 276.85],
        anywhere: 20.0,
        damping: 1.0,
        gravity: 200.0,
        ..Spray::SMALL
    };
    /// Is that of `splash_fish_exit_small.prefab`.
    const LEAP: Spray = Spray {
        count: 10,
        sizes: [7.23, 41.13],
        sideways: 20.0,
        up: [41.67, 109.7],
        life: [0.7, 1.5],
        ..Spray::SMALL
    };
    /// Is that of `splash_fish_exit_large.prefab`, whose pictures are shown 3 times larger.
    const LARGE_LEAP: Spray = Spray {
        count: 15,
        sizes: [21.68, 123.39],
        sideways: 50.0,
        up: [83.34, 219.4],
        ring: 5.0,
        ..Spray::LEAP
    };
}

/// Is one of the waves that a duck makes, seen from the duck.
#[derive(Clone, Copy, Debug)]
struct Wave {
    place: Vec3,
    turn: Quat,
    /// Are how fast they fly along each axis, at least and at most.
    speeds: [[f32; 2]; 3],
    /// Is how much higher than wide they are at most, beyond being as high as wide.
    stretch: f32,
    /// Is how much larger they are, at least and at most.
    sizes: [f32; 2],
    /// Is how fast their time goes.
    pace: f32,
}

/// Are the waves in front of a duck and on both of its sides.
const WAVES: [Wave; 3] = [
    Wave {
        place: vec3(35.23, -1.75, 36.23),
        turn: Quat::from_xyzw(0.0, -0.154_77, 0.0, 0.987_95),
        speeds: [[10.0, 200.0], [-100.0, 100.0], [0.0; 2]],
        stretch: 2.0,
        sizes: [1.0; 2],
        pace: 1.5 * 1.3,
    },
    SIDE,
    Wave {
        place: vec3(33.67, 37.41, 41.08),
        turn: Quat::from_xyzw(0.0, 0.0, 1.0, 0.0),
        ..SIDE
    },
];

/// Is the wave on the right side.
const SIDE: Wave = Wave {
    place: vec3(33.67, -37.41, 41.08),
    turn: Quat::IDENTITY,
    speeds: [[-20.0, 150.0], [-100.0, 1.0], [0.0, 150.0]],
    stretch: 0.0,
    sizes: [0.7, 1.5],
    pace: 1.5 * 1.1,
};

/// Returns random numbers that are always the same for the same seed.
struct Chances(u32);

impl Chances {
    /// Returns the next number between two others.
    fn between(&mut self, low: f32, high: f32) -> f32 {
        self.0 = self.0.wrapping_mul(0x915f_77f5).wrapping_add(0x3c6e_f35f);
        low + (high - low) * chance(self.0)
    }

    /// Returns a place in a ball with a radius of 1, with fewer near its middle.
    fn in_ball(&mut self) -> Vec3 {
        let up = self.between(-1.0, 1.0);
        let around = Vec2::from_angle(self.between(0.0, TAU)) * (1.0 - up * up).sqrt();
        around.extend(up) * self.between(0.0, 1.0).cbrt()
    }

    /// Returns a place in a box of this size around the middle.
    fn in_box(&mut self, size: Vec3) -> Vec3 {
        let mut one = || self.between(-0.5, 0.5);
        vec3(one(), one(), one()) * size
    }
}

impl Effect {
    /// Returns the particles that begin after `from` and up to `to` seconds after the effect, and still live then.
    ///
    /// Without `from`, these are all from its begin on.
    pub(super) fn births(&self, from: Option<f32>, to: f32) -> Vec<Birth> {
        // All of these have their particles at once.
        let is_over = from.is_some_and(|from| from >= 0.0);
        let mut found = match self.kind {
            EffectKind::Sparkles { size } => self.sparkles(size, to),
            EffectKind::Waiting => {
                self.again(1.0, to, |one| vec![one.ring(30.1, 0.75, Vec3::ZERO)])
            }
            EffectKind::Biting => self.again(0.5, to, |one| {
                let spray = Spray {
                    count: 2,
                    ..Spray::SMALL
                };
                one.splash(&spray, one.ring(30.1, 0.75, Vec3::ZERO), Vec3::ZERO)
            }),
            EffectKind::Shedding => {
                let wind = vec3(-50.0, -30.0, 44.57);
                self.again(1.0, to, |one| {
                    vec![one.fluff(13.176, [10.0, 30.0], wind, [1.0, 2.0])]
                })
            }
            EffectKind::Sparks { way } => self.sparks(way),
            EffectKind::Trail {
                rocket,
                way,
                far,
                since,
            } => self.trail(rocket, way, far, since),
            _ if is_over => Vec::new(),
            _ => self.at_once(),
        };
        found.retain(|one| {
            from.is_none_or(|from| one.at > from) && one.at <= to && to - one.at < one.point.life
        });
        found
    }

    /// Returns the particles of an effect that has all of them at its begin.
    fn at_once(&self) -> Vec<Birth> {
        match self.kind {
            EffectKind::Dive { velocity } => {
                let ring = self.ring(182.6, 0.45, velocity * 0.2);
                let mut found = self.splash(&Spray::DIVE, ring, velocity * 0.5);
                found.extend(self.bubbles(velocity * vec3(1.2, 1.2, 0.1)));
                found
            }
            EffectKind::DuckSplash { velocity } => self.duck_splash(velocity),
            EffectKind::Splash => {
                self.splash(&Spray::SMALL, self.ring(44.5, 0.45, Vec3::ZERO), Vec3::ZERO)
            }
            EffectKind::Ripple => vec![self.ring(44.1, 0.75, Vec3::ZERO)],
            EffectKind::Leap { is_large } => {
                let (spray, ring) = match is_large {
                    true => (&Spray::LARGE_LEAP, 166.0),
                    false => (&Spray::LEAP, 92.9),
                };
                self.splash(spray, self.ring(ring, 0.45, Vec3::ZERO), Vec3::ZERO)
            }
            EffectKind::Dust { ahead } => vec![self.dust(ahead)],
            EffectKind::Shake => self.shaken(),
            EffectKind::Burst => self.burst(),
            EffectKind::Fluff => {
                let wind = Vec3::Z * 44.57;
                vec![self.fluff(4.7506, [100.0, 200.0], wind, [1.5, 3.0])]
            }
            EffectKind::Line { velocity } => vec![self.line(velocity)],
            EffectKind::Launch => self.flash(vec3(0.0, 0.0, 14.62), 1.0, None),
            EffectKind::Explosion { rocket } => self.explosion(rocket),
            EffectKind::Print { .. }
            | EffectKind::Sparks { .. }
            | EffectKind::Trail { .. }
            | EffectKind::Sparkles { .. }
            | EffectKind::Waiting
            | EffectKind::Biting
            | EffectKind::Shedding => Vec::new(),
        }
    }

    /// Returns a particle that begins with the effect, for a place and a velocity in inches with z up.
    fn particle(&self, sort: Sort, aside: Vec3, velocity: Vec3, life: f32) -> Birth {
        Birth {
            at: 0.0,
            sort,
            point: SpawnPoint {
                place: on_view(Vec3::from(self.place.translation) + aside),
                velocity: on_view(velocity),
                life,
                color: [1.0; 4],
                pace: 1.0,
                ..default()
            },
        }
    }

    /// Returns what begins again each time that so many seconds have passed.
    fn again(&self, seconds: f32, to: f32, one: impl Fn(&Effect) -> Vec<Birth>) -> Vec<Birth> {
        let last = (to / seconds).floor();
        // Nothing of an earlier one is left.
        let first = ((to - self.kind.lasts()) / seconds).floor().max(0.0);
        let turns = iter::successors(Some(first), |turn| Some(turn + 1.0));
        let turns = turns.take_while(|turn| *turn <= last);
        let all = turns.flat_map(|turn| {
            let effect = Effect {
                seed: self.seed.wrapping_add(turn as u32),
                ..*self
            };
            let births = one(&effect).into_iter();
            births.map(move |birth| Birth {
                at: turn * seconds,
                ..birth
            })
        });
        all.collect()
    }

    /// Returns a ring on the water that grows up to this size, and drifts away.
    fn ring(&self, size: f32, alpha: f32, velocity: Vec3) -> Birth {
        // Waves would hide it right at the height of the water.
        let mut ring = self.particle(Sort::Ring, Vec3::Z, Vec3::ZERO, 0.75);
        ring.point.drift = on_view(velocity.with_z(0.0));
        ring.point.shape[1] = size * METERS;
        ring.point.color[3] = alpha;
        ring
    }

    /// Returns a ring with splashes that fly up, and aside with whatever hit the water this fast.
    fn splash(&self, spray: &Spray, ring: Birth, velocity: Vec3) -> Vec<Birth> {
        /// Is how fast the time of splashes goes.
        const PACE: f32 = 1.5;
        let mut chances = Chances(self.seed);
        let all = (0..spray.count).map(|_| {
            let mut at_most = |most: f32, add: f32| chances.between(-most + add * 0.2, most + add);
            let sideways = [velocity.x, velocity.y].map(|add| at_most(spray.sideways, add));
            let [low, high] = spray.up;
            let up = chances.between(low, high);
            let start = Vec2::from(sideways).extend(up) + chances.in_ball() * spray.anywhere;
            let begin = Vec2::from_angle(chances.between(0.0, TAU)) * spray.ring;
            let life = chances.between(spray.life[0], spray.life[1]);
            let stretch = 1.0 + chances.between(0.0, 2.0);
            let roll = chances.between(-10.0, 10.0).to_radians();
            let [small, large] = spray.sizes.map(|size| size * SCALE * METERS);
            let mut one = self.particle(Sort::Spray, begin.extend(0.0), start, life / PACE);
            one.point.color[3] = chances.between(0.028, 0.824) * 0.45;
            one.point.shape = [small, large, stretch, roll];
            one.point.gravity = spray.gravity * METERS;
            one.point.damping = spray.damping;
            one.point.pace = PACE;
            one
        });
        all.chain([ring]).collect()
    }

    /// Returns the particles of `splash_duck_enter.prefab`, which all go along with the duck.
    fn duck_splash(&self, velocity: Vec3) -> Vec<Birth> {
        let middle = Affine3A::from_translation(vec3(-5.03, -1.75, 21.96));
        let water = Effect {
            place: self.place * middle,
            ..*self
        };
        let mut chances = Chances(self.seed);
        let mut found = vec![water.ring(355.0, 0.45, velocity)];
        for wave in &WAVES {
            let turn = self.place.matrix3.mul_mat3(&Mat3A::from_quat(wave.turn));
            found.extend((0..20).map(|_| {
                let mut between = |[low, high]: [f32; 2]| chances.between(low, high);
                let start = Vec3::from_array(wave.speeds.map(&mut between));
                let life = between([0.7, 1.5]);
                let size = between(wave.sizes) * METERS;
                let stretch = 1.0 + between([0.0, wave.stretch]);
                let roll = between([-10.0, 10.0]).to_radians();
                let alpha = between([0.028, 0.824]) * 0.45;
                let around = Vec2::from_angle(between([0.0, TAU])) * 5.0;
                let begin = around.extend(0.0) + chances.in_ball() * 10.0;
                let aside = self.place.transform_vector3(wave.place) + turn * begin;
                let mut one = self.particle(Sort::Spray, aside, turn * start, life / wave.pace);
                one.point.color[3] = alpha;
                one.point.shape = [16.76 * size, 95.36 * size, stretch, roll];
                one.point.drift = on_view(velocity);
                one.point.gravity = 100.0 * METERS;
                one.point.damping = 0.3;
                one.point.pace = wave.pace;
                one
            }));
        }
        found
    }

    /// Returns the bubbles that someone takes along into the water.
    fn bubbles(&self, velocity: Vec3) -> impl Iterator<Item = Birth> {
        // Splashes have other numbers.
        let mut chances = Chances(!self.seed);
        (0..200).map(move |_| {
            let mut side = |add: f32| chances.between(-40.0 + add * 0.2, 40.0 + add);
            let sideways = vec2(side(velocity.x), side(velocity.y));
            let down = chances.between(-240.0 + velocity.z, -70.0 + velocity.z * 0.2);
            let around = Vec2::from_angle(chances.between(0.0, TAU)) * 20.0;
            let begin = around.extend(0.0) + chances.in_ball() * 10.0;
            let life = chances.between(0.1, 2.5);
            let mut one = self.particle(Sort::Bubble, begin, sideways.extend(down), life);
            one.point.gravity = -chances.between(0.0, 100.0) * METERS;
            one.point.shape[0] = chances.between(1.0, 5.0) * METERS;
            one.point.damping = 0.5;
            one
        })
    }

    /// Returns a ball of dust, which are what `SlideFX` of the players leaves behind.
    fn dust(&self, ahead: Vec3) -> Birth {
        /// Is how large the ball of the game is after its scale.
        const BALL: f32 = 64.0 * 0.06;
        let mut chances = Chances(self.seed);
        let life = chances.between(0.5, 1.0);
        // It goes back and up, in a cone.
        let (sin, cos) = 40.0_f32.to_radians().sin_cos();
        let way = ahead * -cos + Vec3::Z * sin;
        let around = Vec2::from_angle(chances.between(0.0, TAU)) * chances.between(0.0, 1.0).sqrt();
        let (right, up) = way.any_orthonormal_pair();
        let way = (way + (right * around.x + up * around.y) * sin / cos).normalize();
        let speed = chances.between(100.0, 200.0);
        let mut ball = self.particle(Sort::Ball, Vec3::ZERO, way * speed, life);
        ball.point.shape = [BALL * METERS, chances.between(0.0, 1.0), 0.0, 0.0];
        let white = vec3(0.661, 0.693, 0.721).lerp(Vec3::ONE, chances.between(0.0, 1.0));
        ball.point.color = white.extend(1.0).to_array();
        ball
    }

    /// Returns a piece of a dandelion that begins in a ball with this radius, and lives for a time between two.
    fn fluff(&self, radius: f32, speeds: [f32; 2], drift: Vec3, lives: [f32; 2]) -> Birth {
        let mut chances = Chances(self.seed);
        let aside = self.place.transform_vector3(chances.in_ball() * radius);
        let life = chances.between(lives[0], lives[1]);
        let velocity =
            chances.in_ball().normalize_or_zero() * chances.between(speeds[0], speeds[1]);
        let mut fluff = self.particle(Sort::Fluff, aside, velocity, life);
        let roll = chances.between(0.0, TAU);
        fluff.point.shape = [chances.between(3.0, 7.0) * METERS, 0.0, 0.0, roll];
        fluff.point.drift = on_view(drift);
        fluff.point.damping = 0.17;
        let color = vec3(0.674_42, 0.649_95, 0.592_86).lerp(Vec3::ONE, chances.between(0.0, 1.0));
        fluff.point.color = color.extend(1.0).to_array();
        fluff
    }

    /// Returns one of the `SpeedLines` around the place where someone flies away this fast.
    fn line(&self, velocity: Vec3) -> Birth {
        let mut chances = Chances(self.seed);
        let around = Vec2::from_angle(chances.between(0.0, TAU)) * 200.0;
        let aside = around.extend(0.0) + chances.in_ball() * 100.0;
        let life = chances.between(0.2, 0.4);
        let mut faster = || chances.between(1.8, 3.0);
        let velocity = velocity * vec3(faster(), faster(), faster());
        let mut line = self.particle(Sort::Line, aside, velocity, life);
        line.point.shape[0] = 28.66 * METERS;
        let color = vec3(0.497_59, 0.572_09, 0.500_07).lerp(Vec3::ONE, chances.between(0.0, 1.0));
        line.point.color = color.extend(1.0).to_array();
        line
    }

    /// Returns the sparks that fly off a launcher while it moves this far.
    fn sparks(&self, way: Vec3) -> Vec<Birth> {
        const COUNT: u32 = (200.0 * EffectKind::PART) as u32;
        let mut chances = Chances(self.seed);
        let start = self.place.transform_vector3(vec3(-0.04, -2.62, 15.79));
        let all = (0..COUNT).map(|number| {
            let share = number as f32 / COUNT as f32;
            let away = chances.in_ball().normalize_or_zero();
            let velocity = chances.in_ball() * 112.02 + away * chances.between(50.0, 100.0);
            let life = chances.between(0.1, 0.8);
            let mut spark = self.particle(Sort::Spark, start + way * share, velocity, life);
            spark.at = share * EffectKind::PART;
            spark.point.shape = [2.516 * METERS, life, 0.0, 0.0];
            spark.point.gravity = 200.0 * METERS;
            let color = (ORANGE).lerp(vec3(102.62, 96.47, 0.0), chances.between(0.0, 1.0));
            spark.point.color = color.extend(1.0).to_array();
            spark
        });
        all.collect()
    }

    /// Returns the light of a moment at a place seen from the effect, which is this much larger than at a launcher.
    fn flash(&self, aside: Vec3, size: f32, color: Option<Vec3>) -> Vec<Birth> {
        const LIFE: f32 = 0.25;
        let mut chances = Chances(!self.seed);
        let aside = self.place.transform_vector3(aside);
        let mut found: Vec<Birth> = (0..3)
            .map(|_| {
                let mut star = self.particle(Sort::Star, aside, Vec3::ZERO, LIFE);
                let wide = 2.664 * size * chances.between(4.0, 10.0);
                let roll = chances.between(0.0, TAU);
                star.point.shape = [wide * METERS, f32::from(Star::Flash as u8), 0.0, roll];
                let color = YELLOW.lerp(ORANGE, chances.between(0.0, 1.0)) * 124.0;
                star.point.color = color.extend(1.0).to_array();
                star
            })
            .collect();
        found.push(self.glow(aside, 160.0 * size, LIFE, color.unwrap_or(YELLOW)));
        found
    }

    /// Returns the light around something that shines in a color.
    fn glow(&self, aside: Vec3, size: f32, life: f32, color: Vec3) -> Birth {
        let mut glow = self.particle(Sort::Glow, aside, Vec3::ZERO, life);
        glow.point.shape[0] = size * METERS;
        glow.point.color = (color / color.max_element().max(1.0))
            .extend(0.6)
            .to_array();
        glow
    }

    /// Returns what a rocket leaves behind while it flies this far.
    fn trail(&self, rocket: Rocket, way: Vec3, far: f32, since: f32) -> Vec<Birth> {
        /// Is after how many inches it leaves something behind.
        const EVERY: f32 = 2.0;
        // The launcher's rocket makes a wide and slow spiral, and the others a narrow and fast one.
        let (aside, turns, grows) = match rocket {
            Rocket::Player { .. } => (20.0, 0.2, 0.25),
            Rocket::Raid => (10.0, 10.0, 0.25),
            Rocket::Rank => (10.0, 10.0, 0.05),
        };
        let long = way.length();
        let mut chances = Chances(self.seed);
        // The rocket itself never rolls, so the spiral has no jumps between two parts.
        let [right, up] = [Vec3::Y, Vec3::Z].map(|axis| self.place.transform_vector3(axis));
        let count = ((far + long) / EVERY).floor() - (far / EVERY).floor();
        let first = (far / EVERY).floor() * EVERY + EVERY - far;
        let (sin, cos) = 30.0_f32.to_radians().sin_cos();
        let back = -way.normalize_or(Vec3::NEG_Z);
        let mut found: Vec<Birth> = (0..count as u32)
            .map(|number| {
                let passed = first + number as f32 * EVERY;
                let share = passed / long;
                let at = share * EffectKind::PART;
                let turn = Vec2::from_angle(((far + passed) * turns).to_radians());
                let wide = aside * ((since + at) / grows).min(1.0);
                let start = way * share + (right * turn.x + up * turn.y) * wide;
                let any = chances.in_ball();
                let (one, other) = back.any_orthonormal_pair();
                let velocity = back * cos + (one * any.x + other * any.y) * sin;
                let speed = chances.between(10.0, 30.0);
                let life = chances.between(1.0, 2.0);
                let velocity = velocity.normalize_or_zero() * speed;
                let mut ember = self.particle(Sort::Ember, start, velocity, life);
                ember.at = at;
                ember.point.shape = [3.0 * METERS, 0.0, 0.0, chances.between(0.0, TAU)];
                let color = match rocket {
                    Rocket::Player { color } => color,
                    _ => YELLOW.lerp(ORANGE, chances.between(0.0, 1.0)),
                };
                ember.point.color = color.extend(1.0).to_array();
                ember
            })
            .collect();
        if let Rocket::Player { color } = rocket {
            // The stars at the tip go along with it, so one at a time looks like all of them together.
            let mut tip = self.particle(Sort::Star, Vec3::ZERO, Vec3::ZERO, EffectKind::PART);
            tip.point.drift = on_view(way / EffectKind::PART);
            let roll = chances.between(0.0, TAU);
            tip.point.shape = [9.0 * METERS, f32::from(Star::Tip as u8), 0.0, roll];
            tip.point.color = color.extend(1.0).to_array();
            found.insert(0, tip);
        }
        found
    }

    /// Returns a rocket that bursts into stars.
    fn explosion(&self, rocket: Rocket) -> Vec<Birth> {
        let (count, star, size, speeds, lives, friction) = match rocket {
            Rocket::Player { .. } => (300, Star::Large, 8.0, [400.0, 1800.0], [0.5, 2.0], 9.0),
            Rocket::Raid => (100, Star::Small, 12.42, [200.0, 900.0], [0.5, 1.0], 12.0),
            Rocket::Rank => (100, Star::Small, 3.0, [200.0, 300.0], [0.5, 1.0], 12.0),
        };
        let mut chances = Chances(self.seed);
        let mut found: Vec<Birth> = (0..count)
            .map(|_| {
                let mut velocity =
                    chances.in_ball().normalize_or_zero() * chances.between(speeds[0], speeds[1]);
                if matches!(rocket, Rocket::Player { .. }) {
                    velocity += chances.in_ball() * 428.96;
                }
                let life = chances.between(lives[0], lives[1]);
                let mut one = self.particle(Sort::Star, Vec3::ZERO, velocity, life);
                one.point.shape = [size * METERS, f32::from(star as u8), 0.0, 0.0];
                one.point.damping = friction;
                one.point.gravity = 100.0 * METERS;
                one.point.ramp = 2.0;
                let color = match rocket {
                    Rocket::Player { color } => color,
                    _ => YELLOW.lerp(ORANGE, chances.between(0.0, 1.0)) * 24.79,
                };
                one.point.color = color.extend(1.0).to_array();
                one
            })
            .collect();
        match rocket {
            Rocket::Player { color } => found.extend(self.flash(Vec3::ZERO, 2.0, Some(color))),
            Rocket::Raid => found.push(self.glow(Vec3::ZERO, 300.0, 0.4, YELLOW)),
            Rocket::Rank => {
                let mut text = self.particle(Sort::Rank, Vec3::ZERO, Vec3::ZERO, 2.0);
                text.point.shape = [56.32 * METERS, 0.0, 128.0 / 755.0, 0.0];
                found.push(text);
            }
        }
        found
    }

    /// Returns the drops of `dewburst.prefab`, which fall through the ground instead of bouncing.
    fn burst(&self) -> Vec<Birth> {
        let mut chances = Chances(self.seed);
        let all = (0..10).map(|_| {
            let away = chances.in_ball();
            let life = chances.between(1.0, 2.0);
            let start = away * 402.39 + Vec3::Z * 9.0;
            let mut drop = self.particle(Sort::Drop, away * 20.0, start, life);
            drop.point.shape[0] = chances.between(5.0, 8.0) * 1.213 * METERS;
            drop.point.gravity = 1000.0 * METERS;
            drop.point.color = SPLASHING;
            drop
        });
        all.collect()
    }

    /// Returns the drops of `shake_burst.prefab`, which goes 4 times faster than others.
    fn shaken(&self) -> Vec<Birth> {
        const PACE: f32 = 4.0;
        let mut chances = Chances(self.seed);
        let all = (0..20).map(|_| {
            let away = chances.in_ball();
            let life = chances.between(1.0, 2.0);
            let start = away * 36.3 + Vec3::Z * 9.0;
            let mut drop = self.particle(Sort::Drop, away * 10.56, start, life / PACE);
            drop.point.shape[0] = 6.0 * METERS;
            drop.point.gravity = 100.0 * METERS;
            drop.point.ramp = 1.0;
            drop.point.pace = PACE;
            drop.point.color = SPLASHING;
            drop
        });
        all.collect()
    }

    /// Returns the sparkles of `shiny_sparks.prefab`, which come one after another.
    fn sparkles(&self, size: Vec3, to: f32) -> Vec<Birth> {
        /// Is how many seconds each of them is there.
        const LIFE: f32 = 2.0 / 1.5;
        let mut chances = Chances(self.seed);
        let mut found = Vec::new();
        let mut at = 0.0;
        while at <= to {
            let aside = self.place.transform_vector3(chances.in_box(size * 1.1));
            let mut sparkle = self.particle(Sort::Sparkle, aside, Vec3::ZERO, LIFE);
            sparkle.at = at;
            sparkle.point.shape[0] = 1.216 * METERS;
            found.push(sparkle);
            at += chances.between(0.8, 2.0);
        }
        found
    }
}

/// Turns inches with z up into the meters of the view, which has y up.
fn on_view(on_map: Vec3) -> [f32; 3] {
    [on_map.x * METERS, on_map.z * METERS, -on_map.y * METERS]
}

#[cfg(test)]
mod tests {
    use std::f32::consts::FRAC_PI_2;
    use std::time::Duration;

    use super::*;

    /// Returns an effect at the middle of the map.
    fn effect(kind: EffectKind) -> Effect {
        Effect {
            kind,
            place: Affine3A::IDENTITY,
            begin: Duration::ZERO,
            seed: 3,
        }
    }

    /// Is the rocket of a player.
    const BLUE: Rocket = Rocket::Player {
        color: vec3(0.0, 3.285, 24.638),
    };

    /// Returns a part of a trail that goes ahead.
    fn trail(rocket: Rocket) -> EffectKind {
        EffectKind::Trail {
            rocket,
            way: Vec3::X * 50.0,
            far: 101.0,
            since: 1.0,
        }
    }

    #[test]
    fn a_trail_leaves_embers_behind_all_along_its_way() {
        for (rocket, aside) in [(BLUE, 20.0), (Rocket::Raid, 10.0)] {
            let births = effect(trail(rocket)).births(None, EffectKind::PART);
            let embers = births.iter().filter(|one| one.sort == Sort::Ember);
            let embers: Vec<&Birth> = embers.collect();
            assert_eq!(embers.len(), 25);
            for (number, ember) in embers.iter().enumerate() {
                let place = Vec3::from(ember.point.place) / METERS;
                let passed = 1.0 + 2.0 * number as f32;
                assert!((place.x - passed).abs() < 1e-3, "{place}");
                assert!((place.yz().length() - aside).abs() < 1e-3, "{place}");
                let ahead = ember.point.velocity[0] / METERS;
                assert!((-30.1..-8.0).contains(&ahead), "it goes along with {ahead}");
            }
        }
    }

    #[test]
    fn an_explosion_flies_to_all_sides() {
        for (rocket, count) in [(BLUE, 303), (Rocket::Raid, 100), (Rocket::Rank, 100)] {
            let births = effect(EffectKind::Explosion { rocket }).births(None, 0.0);
            let stars = births.iter().filter(|one| one.sort == Sort::Star);
            let ways: Vec<Vec3> = stars.map(|one| one.point.velocity.into()).collect();
            assert_eq!(ways.len(), count);
            for axis in Vec3::AXES {
                let ahead = ways.iter().filter(|way| way.dot(axis) > 0.0).count();
                assert!(
                    (count / 3..count * 2 / 3).contains(&ahead),
                    "{ahead} along {axis}"
                );
            }
            let has_text = births.iter().any(|one| one.sort == Sort::Rank);
            assert_eq!(has_text, rocket == Rocket::Rank);
        }
    }

    #[test]
    fn sparkles_come_and_go_but_are_the_same_at_the_same_moment() {
        let size = Vec3::splat(10.0);
        let sparkles = Effect {
            place: Affine3A::from_translation(Vec3::X * 100.0),
            ..effect(EffectKind::Sparkles { size })
        };
        assert_eq!(sparkles.births(None, 3.0), sparkles.births(None, 3.0));
        for tenth in 1..100 {
            let there = sparkles.births(None, tenth as f32 / 10.0);
            assert!(there.len() <= 2, "{} at once", there.len());
            for one in there {
                let away = Vec3::from(one.point.place) / METERS - Vec3::X * 100.0;
                assert!(away.abs().max_element() <= 5.5 + 1e-3, "{one:?}");
            }
        }
    }

    #[test]
    fn every_effect_ends_but_those_of_a_bobber() {
        let velocity = vec3(0.0, 0.0, -300.0);
        for kind in [
            EffectKind::Dive { velocity },
            EffectKind::DuckSplash { velocity },
            EffectKind::Splash,
            EffectKind::Ripple,
            EffectKind::Shake,
            EffectKind::Burst,
            EffectKind::Dust { ahead: Vec3::X },
            EffectKind::Fluff,
            EffectKind::Line { velocity },
            EffectKind::Leap { is_large: true },
            EffectKind::Sparks { way: Vec3::X },
            EffectKind::Launch,
            trail(Rocket::Raid),
            EffectKind::Explosion {
                rocket: Rocket::Rank,
            },
        ] {
            assert!(!effect(kind).births(None, 0.1).is_empty(), "{kind:?}");
            assert_eq!(effect(kind).births(None, kind.lasts()), []);
        }
        for age in [0.3, 1.3, 77.3] {
            assert_eq!(effect(EffectKind::Waiting).births(None, age).len(), 1);
            assert!(effect(EffectKind::Biting).births(None, age).len() > 1);
            let fluff = effect(EffectKind::Shedding).births(None, age);
            assert!((1..=2).contains(&fluff.len()), "{} at once", fluff.len());
        }
    }

    #[test]
    fn a_duck_makes_waves_on_both_sides() {
        let velocity = Vec3::Y * 50.0;
        let splash = Effect {
            // It looks to the north.
            place: Affine3A::from_rotation_z(FRAC_PI_2),
            ..effect(EffectKind::DuckSplash { velocity })
        };
        let births = splash.births(None, 0.0);
        let sprays = births.iter().filter(|one| one.sort == Sort::Spray);
        let places: Vec<_> = sprays
            .map(|one| Vec3::from(one.point.place) / METERS)
            .collect();
        assert_eq!(places.len(), 60);
        assert!(places.iter().all(|place| place.z < -18.0), "{places:?}");
        let left = places.iter().filter(|place| place.x < -20.0).count();
        let right = places.iter().filter(|place| place.x > 20.0).count();
        assert_eq!([left, right], [20, 20]);
        for birth in &births {
            let drift = Vec3::from(birth.point.drift) / METERS;
            assert!(drift.abs_diff_eq(Vec3::NEG_Z * 50.0, 1e-3), "{drift}");
        }
    }

    #[test]
    fn nothing_is_born_twice_while_playing() {
        for kind in [
            EffectKind::Splash,
            EffectKind::Waiting,
            EffectKind::Biting,
            EffectKind::Shedding,
            EffectKind::Sparkles { size: Vec3::ONE },
            EffectKind::Sparks { way: Vec3::X },
            trail(BLUE),
        ] {
            let effect = effect(kind);
            let born = |step: f32| {
                let mut from = None;
                let mut found = Vec::new();
                for i in 1.. {
                    let to = i as f32 * step;
                    found.extend(effect.births(from, to));
                    from = Some(to);
                    if to > 5.1 {
                        break;
                    }
                }
                found.retain(|one| one.at < 5.0);
                found
            };
            let all = born(0.007);
            assert!(!all.is_empty());
            for step in [0.016, 0.033] {
                assert_eq!(born(step), all, "{kind:?} in steps of {step} s");
            }
        }
    }

    #[test]
    fn a_splash_flies_up_and_bubbles_go_down() {
        let dive = EffectKind::Dive {
            velocity: vec3(0.0, 0.0, -300.0),
        };
        let particles = effect(dive).births(None, 0.05);
        let speed = |sort| {
            let all = particles.iter().filter(|one| one.sort == sort);
            let speeds: Vec<_> = all.map(|one| one.point.velocity[1]).collect();
            speeds.iter().sum::<f32>() / speeds.len() as f32
        };
        assert!(speed(Sort::Spray) > 0.0 && speed(Sort::Bubble) < -1.0);
        let ring = particles.iter().find(|one| one.sort == Sort::Ring).unwrap();
        assert!((ring.point.place[1] / METERS - 1.0).abs() < 1e-6);
    }

    #[test]
    fn bubbles_fly_where_the_dive_went() {
        let velocity = vec3(300.0, 0.0, -400.0);
        let particles = effect(EffectKind::Dive { velocity }).births(None, 0.05);
        let speeds = |wanted| {
            let all = particles.iter().filter(move |one| one.sort == wanted);
            all.map(|one| Vec3::from(one.point.velocity) / METERS)
        };
        // All numbers are those that the game calculates from its prefab.
        for speed in speeds(Sort::Bubble) {
            assert!((32.0..=400.0).contains(&speed.x), "{speed} goes aside");
            assert!((-280.0..=-78.0).contains(&speed.y), "{speed} goes down");
        }
        // How fast someone falls makes no splash fly lower.
        for speed in speeds(Sort::Spray) {
            assert!(speed.y > 44.85 - Spray::DIVE.anywhere, "{speed} goes up");
        }
    }

    #[test]
    fn dust_flies_up_behind_someone() {
        for seed in 0..50 {
            let dust = Effect {
                seed,
                ..effect(EffectKind::Dust { ahead: Vec3::X })
            };
            let [dust] = dust.births(None, 0.2)[..] else {
                panic!("there should be one ball");
            };
            let [ahead, up, _] = dust.point.velocity;
            assert!(ahead < 0.0 && up > 0.0, "{dust:?}");
        }
    }
}
