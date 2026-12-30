//! Shows small effects around characters, such as sparkles.
//!
//! Where each of their particles is only depends on their age, so a recording can stop and go back.

use bevy::asset::RenderAssetUsages;
use std::f32::consts::TAU;

use bevy::math::{Affine3A, Vec3A};
use bevy::mesh::{
    Indices, MeshVertexAttribute, MeshVertexBufferLayoutRef, PrimitiveTopology, VertexFormat,
};
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, RenderPipelineDescriptor, SpecializedMeshPipelineError,
};
use bevy::shader::ShaderRef;
use lycan_map::Sprite;

use super::rain::FAST;
use super::{chance, sprites};
use crate::map::characters::Cast;
use crate::map::haze::HAZE;
use crate::map::materials::blend;

/// Is how far a corner is from the place of its particle to the right and up, in inches.
const CORNER: MeshVertexAttribute =
    MeshVertexAttribute::new("Corner", 0x6c79_6361_6e01, VertexFormat::Float32x2);

/// Is the direction in which a particle flies, or 0 for one that looks at the camera.
const AXIS: MeshVertexAttribute =
    MeshVertexAttribute::new("Axis", 0x6c79_6361_6e02, VertexFormat::Float32x3);
/// Is the number of a picture, with a bit for the light of the map.
const LOOK: MeshVertexAttribute =
    MeshVertexAttribute::new("Look", 0x6c79_6361_6e03, VertexFormat::Uint32);
const LIT: u32 = 256;
/// Is the bit for what lies on the ground, whose mesh is not as exact as its heights.
const GROUND: u32 = 512;
/// Is the number of a ball, which has no picture.
const BALL: u32 = 255;

/// Is the scale of the objects for ripples and splashes in all prefabs of the game.
const SCALE: f32 = 0.772_797_6;

/// Are all small effects at the shown moment.
#[derive(Clone, Debug, Default, PartialEq, Resource)]
pub struct Effects(pub Vec<Effect>);

/// Is something small that shows for a while.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Effect {
    /// Says what it is.
    pub kind: EffectKind,
    /// Is where it is on the map, in inches with z up.
    pub place: Affine3A,
    /// Is for how many seconds it has been there.
    pub age: f32,
    /// Is another number for each, so that they don't all look the same.
    pub seed: u32,
}

/// Says what an effect is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EffectKind {
    /// Lets something sparkle that is this large.
    Sparkles {
        /// Is the size in the space of [`Effect::place`].
        size: Vec3,
    },
    /// Is a splash with bubbles, where someone fell into the water this fast.
    Dive {
        /// Is in inches per second.
        velocity: Vec3,
    },
    /// Is a small splash, such as for a step in shallow water.
    Splash,
    /// Is a ring around a leg in deeper water.
    Ripple,
    /// Is a ball of dust that flies up behind someone who slides.
    Dust {
        /// Is the direction in which they look.
        ahead: Vec3,
    },
    /// Is what a foot leaves on the ground.
    Print {
        /// Is the direction in which they looked.
        ahead: Vec3,
        /// Points away from the ground.
        normal: Vec3,
        /// Says whether it is one of a shoe.
        has_shoes: bool,
    },
    /// Are drops that fly away from someone who shakes them off.
    Shake,
    /// Are the drops of dew that burst.
    Burst,
    /// Are rings around a bobber, for as long as it waits.
    Waiting,
    /// Are rings and splashes around a bobber while a fish bites.
    Biting,
    /// Is the splash of a fish that leaves the water.
    Leap {
        /// Says whether it is a large one.
        is_large: bool,
    },
}

/// Is one picture of an effect.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Particle {
    /// Is missing for a ball.
    sprite: Option<Sprite>,
    place: Vec3,
    size: Vec2,
    pose: Pose,
    color: Vec4,
    /// Is its part of the picture, by its left upper corner and its size.
    part: (Vec2, f32),
}

/// Says to where a particle looks.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Pose {
    /// Looks at the camera, and is turned to the left by this many radians.
    Rolled(f32),
    /// Flies in this direction.
    Along(Vec3),
    /// Lies on the water or on the ground, and has its right and its upper side in these directions.
    Lying([Vec3; 2]),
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

/// Is the material that shows all effects.
#[derive(Asset, AsBindGroup, Clone, Debug, TypePath)]
pub(crate) struct Specks {
    #[texture(0)]
    sparkle: Option<Handle<Image>>,
    #[texture(1)]
    ripple: Option<Handle<Image>>,
    #[texture(2)]
    splash: Option<Handle<Image>>,
    #[texture(3)]
    bubble: Option<Handle<Image>>,
    #[texture(4)]
    #[sampler(10)]
    drop: Option<Handle<Image>>,
    #[texture(5)]
    paw: Option<Handle<Image>>,
    #[texture(6)]
    shoe: Option<Handle<Image>>,
    #[texture(11, dimension = "3d")]
    #[sampler(12)]
    haze: Handle<Image>,
}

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

impl EffectKind {
    /// Returns after how many seconds nothing is left of it, unless it goes on until something ends it.
    #[must_use]
    pub fn lasts(self) -> f32 {
        match self {
            EffectKind::Print { .. } => 12.0,
            _ => 2.5,
        }
    }
}

impl Effect {
    /// Returns everything that it shows now.
    fn particles(&self) -> Vec<Particle> {
        let mut chances = Chances(self.seed);
        match self.kind {
            EffectKind::Sparkles { size } => self.sparkles(size, &mut chances),
            EffectKind::Dive { velocity } => {
                let mut found = self.spray(&Spray::DIVE, velocity * 0.5, &mut chances);
                found.extend(self.ring(182.6, 0.45, velocity * 0.2));
                found.extend(self.bubbles(velocity * vec3(1.2, 1.2, 0.12), &mut chances));
                found
            }
            EffectKind::Splash => {
                let mut found = self.spray(&Spray::SMALL, Vec3::ZERO, &mut chances);
                found.extend(self.ring(44.5, 0.45, Vec3::ZERO));
                found
            }
            EffectKind::Ripple => self.ring(44.1, 0.75, Vec3::ZERO).into_iter().collect(),
            EffectKind::Leap { is_large } => {
                let (spray, ring) = match is_large {
                    true => (&Spray::LARGE_LEAP, 166.0),
                    false => (&Spray::LEAP, 92.9),
                };
                let mut found = self.spray(spray, Vec3::ZERO, &mut chances);
                found.extend(self.ring(ring, 0.45, Vec3::ZERO));
                found
            }
            EffectKind::Dust { ahead } => self.dust(ahead, &mut chances).into_iter().collect(),
            EffectKind::Print {
                ahead,
                normal,
                has_shoes,
            } => self.print(ahead, normal, has_shoes).into_iter().collect(),
            EffectKind::Shake => self.shaken(&mut chances),
            EffectKind::Burst => self.burst(&mut chances),
            EffectKind::Waiting => {
                let again = self.again(1.0, 1);
                again
                    .flat_map(|one| one.ring(30.1, 0.75, Vec3::ZERO))
                    .collect()
            }
            EffectKind::Biting => {
                let again = self.again(0.5, 2);
                let spray = Spray {
                    count: 2,
                    ..Spray::SMALL
                };
                let again = again.flat_map(|one| {
                    let mut found = one.spray(&spray, Vec3::ZERO, &mut Chances(one.seed));
                    found.extend(one.ring(30.1, 0.75, Vec3::ZERO));
                    found
                });
                again.collect()
            }
        }
    }

    /// Returns the last `count` of those that begin again each time that so many seconds have passed.
    fn again(self, seconds: f32, count: u32) -> impl Iterator<Item = Effect> {
        let turn = (self.age / seconds).floor();
        (0..count).map(move |back| Effect {
            age: self.age - (turn - back as f32) * seconds,
            seed: self.seed.wrapping_add((turn as u32).wrapping_sub(back)),
            ..self
        })
    }

    /// Returns a ring on the water that grows up to this size, and drifts away.
    fn ring(&self, size: f32, alpha: f32, velocity: Vec3) -> Option<Particle> {
        let share = self.age / 0.75;
        if !(0.0..1.0).contains(&share) {
            return None;
        }
        let alpha = alpha * along(&[(0.0, 0.0), (0.1, 1.0), (1.0, 0.0)], share);
        // Waves would hide it right at the height of the water.
        let place = self.place.translation + Vec3A::Z;
        Some(Particle {
            sprite: Some(Sprite::Ripple),
            place: Vec3::from(place) + velocity.with_z(0.0) * self.age,
            size: Vec2::splat(size * grown(share)),
            pose: Pose::Lying([Vec3::X, Vec3::Y]),
            color: Vec3::ONE.extend(alpha),
            part: WHOLE,
        })
    }

    /// Returns splashes that fly up, and with whatever hit the water this fast.
    fn spray(&self, spray: &Spray, velocity: Vec3, chances: &mut Chances) -> Vec<Particle> {
        let time = self.age * 1.5;
        let all = (0..spray.count).filter_map(|_| {
            let mut at_most = |most: f32, add: f32| chances.between(-most + add * 0.2, most + add);
            let sideways = [velocity.x, velocity.y].map(|add| at_most(spray.sideways, add));
            let [low, high] = spray.up;
            let up = chances.between(low + velocity.z * 0.2, high + velocity.z);
            let start = Vec2::from(sideways).extend(up) + chances.in_ball() * spray.anywhere;
            let begin = Vec2::from_angle(chances.between(0.0, TAU)) * spray.ring;
            let life = chances.between(spray.life[0], spray.life[1]);
            let stretch = 1.0 + chances.between(0.0, 2.0);
            let roll = chances.between(-10.0, 10.0).to_radians();
            let alpha = chances.between(0.028, 0.824) * 0.45;
            let share = time / life;
            if !(0.0..1.0).contains(&share) {
                return None;
            }
            let flown = fly(start, spray.damping, Vec3::Z * -spray.gravity, time);
            let shown = along(&[(0.0, 0.0), (0.411, 0.53), (1.0, 0.0)], share);
            let [small, large] = spray.sizes;
            let width = (small + (large - small) * grown(share)) * SCALE;
            // Its pictures go down one column after another.
            let picture = (share * 35.0).round();
            let corner = vec2((picture / 8.0).floor(), picture % 8.0) / 8.0;
            Some(Particle {
                sprite: Some(Sprite::Splash),
                place: Vec3::from(self.place.translation) + begin.extend(0.0) + flown,
                size: vec2(width, width * stretch),
                pose: Pose::Rolled(roll),
                color: Vec3::ONE.extend(shown * alpha),
                part: (corner, 0.125),
            })
        });
        all.collect()
    }

    /// Returns the bubbles that someone takes along into the water.
    fn bubbles(&self, velocity: Vec3, chances: &mut Chances) -> Vec<Particle> {
        let all = (0..200).filter_map(|_| {
            let mut side = |add: f32| chances.between(-40.0 + add * 0.2, 40.0 + add);
            let sideways = vec2(side(velocity.x), side(velocity.y));
            let down = chances.between(-240.0 + velocity.z, -70.0 + velocity.z * 0.2);
            let around = Vec2::from_angle(chances.between(0.0, TAU)) * 20.0;
            let begin = around.extend(0.0) + chances.in_ball() * 10.0;
            let life = chances.between(0.1, 2.5);
            let rise = Vec3::Z * chances.between(0.0, 100.0);
            let size = chances.between(1.0, 5.0);
            let share = self.age / life;
            (0.0..1.0).contains(&share).then(|| Particle {
                sprite: Some(Sprite::Bubble),
                place: Vec3::from(self.place.translation)
                    + begin
                    + fly(sideways.extend(down), 0.5, rise, self.age),
                size: Vec2::splat(size),
                pose: Pose::Rolled(0.0),
                color: Vec3::ONE.extend(1.0 - along(&[(0.0, 0.0), (1.0, 1.0)], share)),
                part: WHOLE,
            })
        });
        all.collect()
    }

    /// Returns a ball of dust, which are what `SlideFX` of the players leaves behind.
    fn dust(&self, ahead: Vec3, chances: &mut Chances) -> Option<Particle> {
        /// Is how large the ball of the game is after its scale.
        const BALL: f32 = 64.0 * 0.06;
        let life = chances.between(0.5, 1.0);
        let share = self.age / life;
        if !(0.0..1.0).contains(&share) {
            return None;
        }
        // It goes back and up, in a cone.
        let (sin, cos) = 40.0_f32.to_radians().sin_cos();
        let way = ahead * -cos + Vec3::Z * sin;
        let around = Vec2::from_angle(chances.between(0.0, TAU)) * chances.between(0.0, 1.0).sqrt();
        let (right, up) = way.any_orthonormal_pair();
        let way = (way + (right * around.x + up * around.y) * sin / cos).normalize();
        let speed = chances.between(100.0, 200.0);
        let large = along(&[(0.0, 0.0), (0.033, 3.0), (1.0, 0.0)], share);
        let small = along(&[(0.0, 0.0), (0.077, 1.46), (1.0, 0.0)], share);
        let size = small + (large - small) * chances.between(0.0, 1.0);
        let alpha = along(&[(0.0, 1.0), (0.48, 1.0), (1.0, 0.0)], share);
        let white = vec3(0.661, 0.693, 0.721).lerp(Vec3::ONE, chances.between(0.0, 1.0));
        Some(Particle {
            sprite: None,
            place: Vec3::from(self.place.translation) + way * speed * self.age,
            size: Vec2::splat(size * BALL),
            pose: Pose::Rolled(0.0),
            color: white.extend(alpha),
            part: WHOLE,
        })
    }

    /// Returns what a foot leaves on the ground, which fades in the end (`FootstepFxManager.cs`).
    ///
    /// shortcut: it only has its color, add its bumps once it is known how the game lights them.
    fn print(&self, ahead: Vec3, normal: Vec3, has_shoes: bool) -> Option<Particle> {
        /// Is for how long it stays as it is, and how long it takes to fade.
        const STAYS: f32 = 2.0;
        const FADES: f32 = 10.0;
        let left = 1.0 - ((self.age - STAYS) / FADES).max(0.0);
        // Each has its own size in inches, and mixes its color differently with the ground.
        let (sprite, size, strength) = match has_shoes {
            true => (Sprite::Shoe, vec2(8.5, 10.3), 0.101),
            false => (Sprite::Paw, vec2(10.0, 10.0), 0.462),
        };
        let up = ahead.reject_from_normalized(normal).normalize_or_zero();
        (self.age >= 0.0 && left > 0.0).then(|| Particle {
            sprite: Some(sprite),
            place: self.place.translation.into(),
            size,
            pose: Pose::Lying([up.cross(normal), up]),
            color: Vec3::ONE.extend(strength * left),
            part: WHOLE,
        })
    }

    /// Returns the drops of `dewburst.prefab`, which fall through the ground instead of bouncing.
    fn burst(&self, chances: &mut Chances) -> Vec<Particle> {
        let all = (0..10).filter_map(|_| {
            let away = chances.in_ball();
            let life = chances.between(1.0, 2.0);
            let size = chances.between(5.0, 8.0) * 1.213;
            let start = away * 402.39 + Vec3::Z * 9.0;
            let fallen = Vec3::NEG_Z * 1000.0 * self.age;
            (self.age < life).then(|| Particle {
                sprite: Some(Sprite::Drop),
                place: Vec3::from(self.place.translation)
                    + away * 20.0
                    + (start + fallen / 2.0) * self.age,
                size: Vec2::splat(size),
                pose: Pose::Along(start + fallen),
                color: SPLASHING,
                part: WHOLE,
            })
        });
        all.collect()
    }

    /// Returns the drops of `shake_burst.prefab`, which goes 4 times faster than others.
    fn shaken(&self, chances: &mut Chances) -> Vec<Particle> {
        let time = self.age * 4.0;
        let all = (0..20).filter_map(|_| {
            let away = chances.in_ball();
            let life = chances.between(1.0, 2.0);
            let share = time / life;
            if !(0.0..1.0).contains(&share) {
                return None;
            }
            let start = away * 36.3 + Vec3::Z * 9.0;
            // They fall faster and faster, with 100 inches per second and second in the end.
            let fallen = Vec3::NEG_Z * 100.0 * time * time / life;
            let size = along(&[(0.0, 0.0), (0.4, 6.0), (0.8, 6.0), (1.0, 0.0)], share);
            Some(Particle {
                sprite: Some(Sprite::Drop),
                place: Vec3::from(self.place.translation)
                    + away * 10.56
                    + start * time
                    + fallen * time / 6.0,
                size: Vec2::splat(size),
                pose: Pose::Along(start + fallen / 2.0),
                color: SPLASHING,
                part: WHOLE,
            })
        });
        all.collect()
    }

    /// Returns the sparkles of `shiny_sparks.prefab`, which come one after another.
    fn sparkles(&self, size: Vec3, chances: &mut Chances) -> Vec<Particle> {
        /// Is how many seconds each of them is there.
        const LIFE: f32 = 2.0 / 1.5;
        let mut found = Vec::new();
        let mut begin = 0.0;
        while begin <= self.age {
            let place = self.place.transform_point3(chances.in_box(size * 1.1));
            let share = (self.age - begin) / LIFE;
            begin += chances.between(0.8, 2.0);
            if share >= 1.0 {
                continue;
            }
            let bright = along(&[(0.0, 0.0), (0.2, 500.0), (1.0, 0.0)], share);
            let alpha = 0.8 * (1.0 - share * share);
            let width = along(&[(0.0, 0.0), (0.1, 0.99), (0.27, 1.0), (0.85, 0.82)], share);
            found.push(Particle {
                sprite: Some(Sprite::Sparkle),
                place,
                size: Vec2::splat(1.216 * width),
                pose: Pose::Rolled(0.0),
                color: Vec3::splat(bright).extend(alpha),
                part: WHOLE,
            });
        }
        found
    }
}

/// Is the color of drops that fly away from someone.
const SPLASHING: Vec4 = vec4(0.795, 0.905, 1.0, 0.74);
/// Is all of a picture.
const WHOLE: (Vec2, f32) = (Vec2::ZERO, 1.0);

/// Returns how far a splash or a ring has grown after a share of its time, which is fast at first.
fn grown(share: f32) -> f32 {
    share * (1.8867 + share * (0.3411 * share - 1.2277))
}

/// Returns how far something flies in some time that gets slower and is pulled, like in the game.
fn fly(mut velocity: Vec3, damping: f32, force: Vec3, time: f32) -> Vec3 {
    /// Is about a frame of the game.
    const STEP: f32 = 1.0 / 60.0;
    let mut place = Vec3::ZERO;
    let mut left = time;
    while left > 0.0 {
        let step = left.min(STEP);
        let speed = velocity.length();
        let slower = (speed - speed.max(100.0) * damping * step).max(0.0);
        velocity = velocity.normalize_or_zero() * slower + force * step;
        place += velocity * step;
        left -= step;
    }
    place
}

/// Returns the height of a curve that is flat at each of these points, whose first numbers go up.
fn along(points: &[(f32, f32)], at: f32) -> f32 {
    let next = points.iter().position(|(x, _)| *x > at);
    match next {
        Some(0) => points[0].1,
        Some(next) => {
            let [(start, from), (end, to)] = [points[next - 1], points[next]];
            let share = (at - start) / (end - start);
            from + (to - from) * share * share * (3.0 - 2.0 * share)
        }
        None => points.last().map_or(0.0, |(_, last)| *last),
    }
}

/// Shows all effects, whose pictures come with the characters.
pub(in crate::map) fn draw(
    mut commands: Commands,
    effects: Res<Effects>,
    cast: Res<Cast>,
    mut seen: Local<u32>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<Specks>>,
    mut shown: Query<(Entity, &Mesh3d, &mut Visibility), With<MeshMaterial3d<Specks>>>,
) {
    if std::mem::replace(&mut *seen, cast.version()) != cast.version() {
        for (entity, ..) in &shown {
            commands.entity(entity).despawn();
        }
        if !cast.is_ready() {
            return;
        }
        let specks = Specks {
            sparkle: cast.sprite(Sprite::Sparkle),
            ripple: cast.sprite(Sprite::Ripple),
            splash: cast.sprite(Sprite::Splash),
            bubble: cast.sprite(Sprite::Bubble),
            drop: cast.sprite(Sprite::Drop),
            paw: cast.sprite(Sprite::Paw),
            shoe: cast.sprite(Sprite::Shoe),
            haze: HAZE,
        };
        commands.spawn((
            // The graphics card can't have a mesh without corners.
            Mesh3d(meshes.add(squares(&[NOTHING]))),
            MeshMaterial3d(materials.add(specks)),
            Visibility::Hidden,
            Transform::default(),
            sprites(),
        ));
        return;
    }
    for (_, mesh, mut visibility) in &mut shown {
        if !effects.is_changed() && !visibility.is_added() {
            continue;
        }
        let particles = effects.0.iter().flat_map(Effect::particles);
        // Those without a picture would be white.
        let particles = particles.filter(|one| {
            one.sprite
                .is_none_or(|sprite| cast.sprite(sprite).is_some())
        });
        let particles: Vec<_> = particles.collect();
        visibility.set_if_neq(match particles.is_empty() {
            true => Visibility::Hidden,
            false => Visibility::Inherited,
        });
        if !particles.is_empty()
            && let Some(mut mesh) = meshes.get_mut(&mesh.0)
        {
            *mesh = squares(&particles);
        }
    }
}

/// Is a particle that nobody can see.
const NOTHING: Particle = Particle {
    sprite: Some(Sprite::Sparkle),
    place: Vec3::ZERO,
    size: Vec2::ZERO,
    pose: Pose::Lying([Vec3::X, Vec3::Y]),
    color: Vec4::ZERO,
    part: WHOLE,
};

/// Returns a square for each particle.
///
/// The shader turns those to the camera that don't lie on the water, so all of their corners have the same place.
fn squares(particles: &[Particle]) -> Mesh {
    const CORNERS: [Vec2; 4] = [
        Vec2::new(-0.5, -0.5),
        Vec2::new(0.5, -0.5),
        Vec2::new(0.5, 0.5),
        Vec2::new(-0.5, 0.5),
    ];
    let each = || {
        particles
            .iter()
            .flat_map(|one| CORNERS.map(|corner| (one, corner)))
    };
    let places: Vec<_> = each()
        .map(|(one, corner)| match one.pose {
            Pose::Lying([right, up]) => {
                let corner = corner * one.size;
                one.place + right * corner.x + up * corner.y
            }
            _ => one.place,
        })
        .collect();
    let corners: Vec<_> = each()
        .map(|(one, corner)| match one.pose {
            Pose::Rolled(roll) => Vec2::from_angle(roll).rotate(corner * one.size),
            Pose::Along(_) => corner * one.size,
            Pose::Lying(_) => Vec2::ZERO,
        })
        .collect();
    let axes: Vec<_> = each()
        .map(|(one, _)| match one.pose {
            Pose::Along(axis) => axis,
            _ => Vec3::ZERO,
        })
        .collect();
    let looks: Vec<_> = each()
        .map(|(one, _)| match one.sprite {
            None => BALL | LIT,
            // The game doesn't light these.
            Some(sprite @ (Sprite::Sparkle | Sprite::Drop)) => sprite as u32,
            Some(sprite @ (Sprite::Paw | Sprite::Shoe)) => sprite as u32 | LIT | GROUND,
            Some(sprite) => sprite as u32 | LIT,
        })
        .collect();
    let uvs: Vec<_> = each()
        .map(|(one, corner)| one.part.0 + vec2(corner.x + 0.5, 0.5 - corner.y) * one.part.1)
        .collect();
    let colors: Vec<_> = each().map(|(one, _)| one.color).collect();
    let count = particles.len() as u32;
    let indices = (0..count).flat_map(|i| [0, 1, 2, 0, 2, 3].map(|corner| i * 4 + corner));
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, places)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
    .with_inserted_attribute(CORNER, corners)
    .with_inserted_attribute(AXIS, axes)
    .with_inserted_attribute(LOOK, looks)
    .with_inserted_indices(Indices::U32(indices.collect()))
}

impl Material for Specks {
    fn vertex_shader() -> ShaderRef {
        "embedded://lycan_render/map/sprites/effects.wesl".into()
    }

    fn fragment_shader() -> ShaderRef {
        "embedded://lycan_render/map/sprites/effects.wesl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }

    fn specialize(
        _: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        layout: &MeshVertexBufferLayoutRef,
        _: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        let layout = layout.0.get_layout(&[
            Mesh::ATTRIBUTE_POSITION.at_shader_location(0),
            Mesh::ATTRIBUTE_UV_0.at_shader_location(1),
            Mesh::ATTRIBUTE_COLOR.at_shader_location(2),
            CORNER.at_shader_location(3),
            AXIS.at_shader_location(4),
            LOOK.at_shader_location(5),
        ])?;
        descriptor.vertex.buffers = vec![layout];
        descriptor.primitive.cull_mode = None;
        blend(descriptor, FAST);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sparkles_come_and_go_but_look_the_same_at_the_same_moment() {
        let at = |age| Effect {
            kind: EffectKind::Sparkles {
                size: Vec3::splat(10.0),
            },
            place: Affine3A::from_translation(Vec3::X * 100.0),
            age,
            seed: 7,
        };
        assert_eq!(at(3.0).particles(), at(3.0).particles());
        assert!(at(-0.1).particles().is_empty());
        for tenth in 1..100 {
            let sparkles = at(tenth as f32 / 10.0).particles();
            assert!(sparkles.len() <= 2, "{} at once", sparkles.len());
            for one in sparkles {
                let away = (one.place - Vec3::X * 100.0).abs().max_element();
                assert!(away <= 5.5 && one.size.x <= 1.216, "{one:?}");
            }
        }
    }

    /// Returns an effect at the middle of the map.
    fn effect(kind: EffectKind, age: f32) -> Effect {
        Effect {
            kind,
            place: Affine3A::IDENTITY,
            age,
            seed: 3,
        }
    }

    #[test]
    fn every_effect_ends_but_those_of_a_bobber() {
        let velocity = vec3(0.0, 0.0, -300.0);
        for kind in [
            EffectKind::Dive { velocity },
            EffectKind::Splash,
            EffectKind::Ripple,
            EffectKind::Shake,
            EffectKind::Burst,
            EffectKind::Dust { ahead: Vec3::X },
            EffectKind::Leap { is_large: true },
        ] {
            assert!(!effect(kind, 0.1).particles().is_empty(), "{kind:?}");
            assert_eq!(effect(kind, kind.lasts()).particles(), []);
        }
        for age in [0.3, 1.3, 77.3] {
            assert_eq!(effect(EffectKind::Waiting, age).particles().len(), 1);
            assert!(effect(EffectKind::Biting, age).particles().len() > 1);
        }
    }

    #[test]
    fn a_splash_flies_up_and_bubbles_go_down() {
        let dive = EffectKind::Dive {
            velocity: vec3(0.0, 0.0, -300.0),
        };
        let particles = effect(dive, 0.1).particles();
        let height = |sprite| {
            let mut all = particles.iter().filter(|one| one.sprite == Some(sprite));
            let count = all.clone().count() as f32;
            all.by_ref().map(|one| one.place.z).sum::<f32>() / count
        };
        assert!(height(Sprite::Splash) > 0.0 && height(Sprite::Bubble) < -5.0);
        assert!((height(Sprite::Ripple) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn a_print_points_ahead_on_its_slope_and_fades() {
        let normal = vec3(-1.0, 0.0, 1.0).normalize();
        let kind = EffectKind::Print {
            ahead: Vec3::X,
            normal,
            has_shoes: false,
        };
        let print = |age| effect(kind, age).particles()[0];
        let Pose::Lying([right, up]) = print(1.0).pose else {
            panic!("it should lie on the ground");
        };
        assert!(
            up.abs_diff_eq(vec3(1.0, 0.0, 1.0).normalize(), 1e-6),
            "{up}"
        );
        assert!(right.abs_diff_eq(Vec3::NEG_Y, 1e-6), "{right}");
        assert!((print(7.0).color.w - print(2.0).color.w / 2.0).abs() < 1e-6);
        assert_eq!(effect(kind, kind.lasts()).particles(), []);
    }

    #[test]
    fn dust_flies_up_behind_someone() {
        for seed in 0..50 {
            let dust = Effect {
                seed,
                ..effect(EffectKind::Dust { ahead: Vec3::X }, 0.2)
            };
            let [dust] = dust.particles()[..] else {
                panic!("there should be one ball");
            };
            assert!(dust.place.x < 0.0 && dust.place.z > 0.0, "{dust:?}");
            assert!(dust.size.x <= 11.6);
        }
    }

    #[test]
    fn nothing_flies_backwards_because_it_gets_slower() {
        let far = |time| fly(Vec3::X * 50.0, 1.0, Vec3::ZERO, time).x;
        assert!(far(0.1) > 0.0 && far(0.4) > far(0.1));
        assert!((far(3.0) - far(1.0)).abs() < 1e-4);
        let fallen = fly(Vec3::ZERO, 0.0, Vec3::NEG_Z * 100.0, 1.0).z;
        assert!((fallen + 50.0).abs() < 1.0, "{fallen}");
    }

    #[test]
    fn a_curve_goes_through_its_points() {
        let points = [(0.0, 1.0), (0.5, 3.0), (1.0, 0.0)];
        let heights = [-1.0, 0.0, 0.25, 0.5, 1.0, 2.0].map(|at| along(&points, at));
        assert_eq!(heights, [1.0, 1.0, 2.0, 3.0, 0.0, 0.0]);
    }
}
