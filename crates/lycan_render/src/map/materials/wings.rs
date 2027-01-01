//! Has the material for the wings of insects that fly, whose shader is a port of that of the game.

use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, BlendState, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError,
};
use bevy::shader::ShaderRef;

use super::{blend, see_through};
use crate::map::haze::HAZE;

/// Are wings that beat too fast to be seen.
#[derive(Asset, AsBindGroup, Clone, Debug, TypePath)]
pub(crate) struct Wings {
    #[uniform(0)]
    look: Look,
    #[sampler(1)]
    #[texture(2)]
    color: Option<Handle<Image>>,
    #[texture(3, dimension = "3d")]
    #[sampler(4)]
    haze: Handle<Image>,
}

/// Has the values of [`lycan_map::Wings`] in the form that shaders need.
#[derive(Clone, Copy, Debug, ShaderType)]
struct Look {
    speed: f32,
    trail: f32,
    strength: f32,
    roughness: f32,
}

impl Wings {
    /// Creates the material with these textures.
    pub(crate) fn new(
        material: &lycan_map::Material,
        wings: lycan_map::Wings,
        textures: &[Handle<Image>],
    ) -> Self {
        Wings {
            look: Look {
                speed: wings.speed,
                trail: wings.trail,
                strength: wings.strength,
                roughness: material.roughness,
            },
            color: material.texture.map(|number| textures[number].clone()),
            haze: HAZE,
        }
    }
}

impl Material for Wings {
    fn fragment_shader() -> ShaderRef {
        "embedded://lycan_render/map/materials/wings.wesl".into()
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
        blend(descriptor, see_through(BlendState::ALPHA_BLENDING.color));
        Ok(())
    }
}
