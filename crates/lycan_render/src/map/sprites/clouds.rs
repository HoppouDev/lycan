//! Lets clouds come and go high above the map, like the game does with particles.

use std::f32::consts::TAU;

use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError,
};
use bevy::shader::ShaderRef;
use lycan_map::Change;

use super::{COVERING, chance, sprites, squares};
use crate::map::CurrentWeather;
use crate::map::haze::HAZE;
use crate::map::land::Land;

/// Is the most clouds that there can be, because no weather of the game has more.
const MOST: usize = 50;
/// Is how high clouds are in inches, and how much lower those at the edge are.
const HEIGHT: f32 = 32440.0;
const DROP: f32 = 20000.0;
/// Is how far away from the middle they are at most.
const RADIUS: f32 = 100_000.0;
/// Is from which part of that on they get lower, and how steeply they end.
const FLAT: f32 = 0.6;
const STEEPNESS: f32 = 3.3 * (1.0 - FLAT);
/// Are the least and the largest width of a cloud.
const WIDTHS: [f32; 2] = [100_000.0, 225_000.0];
/// Is how many inches the fastest cloud moves in a second.
const SPEED: f32 = 2500.0;
/// Are the shortest and the longest time that a cloud is there in seconds.
const LIVES: [f32; 2] = [10.0, 30.0];
/// Is after how many seconds nobody can see any more what was there before a change.
const SETTLED: f32 = 30.0;
/// Is after how many seconds the clock of Bevy starts again for shaders.
const HOUR: f32 = 3600.0;

/// Is the material that shows all clouds.
#[derive(Asset, AsBindGroup, Clone, Debug, TypePath)]
pub(crate) struct Cover {
    #[uniform(0)]
    look: Look,
    #[texture(1)]
    #[sampler(2)]
    picture: Handle<Image>,
    #[texture(3, dimension = "3d")]
    #[sampler(4)]
    haze: Handle<Image>,
}

/// Has the same fields as in the shader.
#[derive(Clone, Copy, Debug, PartialEq, ShaderType)]
struct Look {
    colors: [Vec4; 2],
    clouds: [Cloud; MOST],
}

/// Is a cloud, or nothing without any life.
#[derive(Clone, Copy, Debug, Default, PartialEq, ShaderType)]
struct Cloud {
    /// Is where it began, in inches with z up.
    place: Vec3,
    /// Is how many inches it moves to the east in a second.
    speed: f32,
    /// Is the direction to its right, divided by its width.
    right: Vec2,
    /// Says how much it has of the second color.
    shade: f32,
    /// Is when it began, on the clock that shaders have.
    born: f32,
    /// Is how many seconds it is there.
    life: f32,
}

/// Is how old the clouds are that replace others.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Ages {
    New,
    Any,
}

/// Is the sky above the map.
#[derive(Component, Debug)]
pub(in crate::map) struct Sky {
    middle: Vec3,
    /// Counts all clouds so far, so that each one is another.
    count: u32,
    /// Is the number of the last weather, once there was one.
    last: Option<usize>,
}

/// Returns the sky for a map that has clouds.
pub(in crate::map) fn sky(
    clouds: &lycan_map::Clouds,
    images: &[Handle<Image>],
    meshes: &mut Assets<Mesh>,
    covers: &mut Assets<Cover>,
    root: Entity,
) -> impl Bundle {
    let cover = Cover {
        look: Look {
            colors: [Vec4::ONE; 2],
            clouds: [Cloud::default(); MOST],
        },
        picture: images[clouds.picture].clone(),
        haze: HAZE,
    };
    let sky = Sky {
        middle: clouds.middle,
        count: 0,
        last: None,
    };
    (
        sky,
        Mesh3d(meshes.add(squares(1))),
        MeshMaterial3d(covers.add(cover)),
        Visibility::Hidden,
        sprites(root),
    )
}

/// Lets clouds begin while the weather has more than there are.
pub(in crate::map) fn follow(
    land: Res<Land>,
    weather: Res<CurrentWeather>,
    time: Res<Time<Virtual>>,
    mut covers: ResMut<Assets<Cover>>,
    mut skies: Query<(&mut Sky, &MeshMaterial3d<Cover>, &mut Visibility)>,
) {
    let Some(known) = land.weather() else { return };
    let air = known.air(&weather.0);
    for (mut sky, cover, mut visibility) in &mut skies {
        let Some(last) = covers.get(cover).map(|cover| cover.look) else {
            continue;
        };
        let mut look = Look {
            colors: air.cloud_colors.map(|color| color.extend(1.0)),
            ..last
        };
        let now = time.elapsed_secs_wrapped();
        // Whoever goes to another time sees all clouds that belong there.
        let Change { from, to, since } = weather.0;
        let is_other = sky.last.replace(to) != Some(to);
        let is_old = from == to || since.as_secs_f32() >= SETTLED;
        let ages = match is_other && is_old {
            true => {
                look.clouds = [Cloud::default(); MOST];
                Ages::Any
            }
            false => Ages::New,
        };
        sky.fill(&mut look.clouds, air.clouds, now, ages);
        visibility.set_if_neq(match look.clouds.iter().any(|cloud| cloud.life > 0.0) {
            true => Visibility::Inherited,
            false => Visibility::Hidden,
        });
        // Each access tells Bevy to prepare the material again.
        if look != last
            && let Some(mut cover) = covers.get_mut(cover)
        {
            cover.look = look;
        }
    }
}

impl Sky {
    /// Replaces clouds that are over, as long as there are fewer than `most`.
    fn fill(&mut self, clouds: &mut [Cloud; MOST], most: f32, now: f32, ages: Ages) {
        for cloud in &mut *clouds {
            if cloud.age(now) >= cloud.life {
                *cloud = Cloud::default();
            }
        }
        let there = clouds.iter().filter(|cloud| cloud.life > 0.0).count();
        let missing = (most as usize).min(MOST).saturating_sub(there);
        let free = clouds.iter_mut().filter(|cloud| cloud.life == 0.0);
        for cloud in free.take(missing) {
            self.count = self.count.wrapping_add(1);
            *cloud = Cloud::new(self.middle, self.count, now);
            if ages == Ages::Any {
                let age = chance(self.count.wrapping_mul(7919)) * cloud.life;
                cloud.born = (now - age).rem_euclid(HOUR);
            }
        }
    }
}

impl Cloud {
    /// Returns a cloud that begins now, and looks different for each `number`.
    fn new(middle: Vec3, number: u32, now: f32) -> Self {
        let any = |trait_: u32| chance(number.wrapping_mul(16).wrapping_add(trait_));
        let between = |[least, most]: [f32; 2], share: f32| least + (most - least) * share;
        // The root spreads them evenly over the circle.
        let distance = any(0).sqrt();
        let aside = Vec2::from_angle(any(1) * TAU) * distance * RADIUS;
        Cloud {
            place: (middle.xy() + aside).extend(HEIGHT - DROP * lowered(distance)),
            speed: any(4) * SPEED,
            right: Vec2::from_angle(any(2) * TAU) / between(WIDTHS, any(3)),
            shade: any(5),
            born: now,
            life: between(LIVES, any(6)),
        }
    }

    /// Returns for how long it has been there, also when the clock started again meanwhile.
    fn age(&self, now: f32) -> f32 {
        (now - self.born).rem_euclid(HOUR)
    }
}

/// Returns how much lower clouds are at a distance, both from 0 to 1.
fn lowered(distance: f32) -> f32 {
    let share = ((distance - FLAT) / (1.0 - FLAT)).clamp(0.0, 1.0);
    share * share * (share * (STEEPNESS - 2.0) + 3.0 - STEEPNESS)
}

impl Material for Cover {
    fn vertex_shader() -> ShaderRef {
        "embedded://lycan_render/map/sprites/clouds.wesl".into()
    }

    fn fragment_shader() -> ShaderRef {
        "embedded://lycan_render/map/sprites/clouds.wesl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }

    fn specialize(
        _: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &MeshVertexBufferLayoutRef,
        _: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        let targets = descriptor.fragment.iter_mut();
        for target in targets.flat_map(|fragment| fragment.targets.iter_mut().flatten()) {
            target.blend = Some(COVERING);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count(clouds: &[Cloud; MOST]) -> usize {
        clouds.iter().filter(|cloud| cloud.life > 0.0).count()
    }

    fn empty() -> (Sky, [Cloud; MOST]) {
        let sky = Sky {
            middle: Vec3::ZERO,
            count: 0,
            last: None,
        };
        (sky, [Cloud::default(); MOST])
    }

    #[test]
    fn clouds_are_replaced_while_the_weather_has_some_and_end_afterwards() {
        let (mut sky, mut clouds) = empty();
        // The clock of shaders starts again on the way.
        let at = |second: u32| (3500.0 + second as f32) % HOUR;
        for second in 0..200 {
            sky.fill(&mut clouds, 50.9, at(second), Ages::New);
            assert_eq!(count(&clouds), 50, "after {second} s");
        }
        assert!(sky.count > 300, "only {} clouds were there", sky.count);
        for second in 200..230 {
            sky.fill(&mut clouds, 0.0, at(second), Ages::New);
        }
        assert_eq!(count(&clouds), 0);
    }

    #[test]
    fn clouds_that_were_there_already_are_of_all_ages() {
        for ages in [Ages::New, Ages::Any] {
            let (mut sky, mut clouds) = empty();
            sky.fill(&mut clouds, 50.0, 10.0, ages);
            let has_old = clouds
                .iter()
                .any(|cloud| cloud.age(10.0) > 5.0 && cloud.life > 0.0);
            assert_eq!(has_old, ages == Ages::Any);
            assert_eq!(count(&clouds), 50);
        }
    }

    #[test]
    fn clouds_at_the_edge_are_the_lowest() {
        assert_eq!([0.0, FLAT, 1.0].map(lowered), [0.0, 0.0, 1.0]);
        assert!(lowered(0.8) > 0.0 && lowered(0.8) < 1.0);
    }
}
