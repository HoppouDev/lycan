//! Shows small effects around characters, such as sparkles.
//!
//! Where each of their particles is only depends on their age, so a recording can stop and go back.

use bevy::asset::RenderAssetUsages;
use bevy::math::Affine3A;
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

/// Is how far a corner is from the middle of its square to the right and up, in inches.
const CORNER: MeshVertexAttribute =
    MeshVertexAttribute::new("Corner", 0x6c79_6361_6e01, VertexFormat::Float32x2);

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
}

/// Is one picture of an effect, which looks at the camera.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Particle {
    place: Vec3,
    size: f32,
    color: Vec4,
}

/// Is the material that shows all effects.
#[derive(Asset, AsBindGroup, Clone, Debug, TypePath)]
pub(crate) struct Specks {
    #[texture(0)]
    #[sampler(1)]
    sparkle: Option<Handle<Image>>,
    #[texture(2, dimension = "3d")]
    #[sampler(3)]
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

    /// Returns a place in a box of this size around the middle.
    fn in_box(&mut self, size: Vec3) -> Vec3 {
        let mut one = || self.between(-0.5, 0.5);
        vec3(one(), one(), one()) * size
    }
}

impl Effect {
    /// Returns everything that it shows now.
    fn particles(&self) -> Vec<Particle> {
        let mut chances = Chances(self.seed);
        match self.kind {
            EffectKind::Sparkles { size } => self.sparkles(size, &mut chances),
        }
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
                place,
                size: 1.216 * width,
                color: Vec3::splat(bright).extend(alpha),
            });
        }
        found
    }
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
            haze: HAZE,
        };
        commands.spawn((
            // The graphics card can't have a mesh without corners.
            Mesh3d(meshes.add(squares(&[Particle::default()]))),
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
        let particles: Vec<_> = effects.0.iter().flat_map(Effect::particles).collect();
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

/// Returns a square for each particle, whose corners all have the place of its middle.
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
    let places: Vec<_> = each().map(|(one, _)| one.place).collect();
    let corners: Vec<_> = each().map(|(one, corner)| corner * one.size).collect();
    let uvs: Vec<_> = each()
        .map(|(_, corner)| vec2(corner.x + 0.5, 0.5 - corner.y))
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
                assert!(away <= 5.5 && one.size <= 1.216, "{one:?}");
            }
        }
    }

    #[test]
    fn a_curve_goes_through_its_points() {
        let points = [(0.0, 1.0), (0.5, 3.0), (1.0, 0.0)];
        let heights = [-1.0, 0.0, 0.25, 0.5, 1.0, 2.0].map(|at| along(&points, at));
        assert_eq!(heights, [1.0, 1.0, 2.0, 3.0, 0.0, 0.0]);
    }
}
