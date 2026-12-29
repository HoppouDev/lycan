//! Has the material for glass on a map, whose shader is a port of that of the game.

use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{Material, MaterialPipeline, MaterialPipelineKey};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, BlendComponent, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError,
};
use bevy::shader::ShaderRef;

use super::{blend, see_through};
use crate::map::haze::HAZE;

/// Is glass on a map.
#[derive(Asset, AsBindGroup, Clone, Debug, TypePath)]
pub(crate) struct Glass {
    #[uniform(0)]
    look: Look,
    #[sampler(1)]
    #[texture(2)]
    color: Option<Handle<Image>>,
    #[texture(3)]
    bumps: Option<Handle<Image>>,
    #[texture(4, dimension = "3d")]
    #[sampler(5)]
    haze: Handle<Image>,
}

/// Has the values of [`lycan_map::Glass`] in the form that shaders need.
#[derive(Clone, Copy, Debug, ShaderType)]
struct Look {
    tint: Vec3,
    roughness: f32,
    absorption: f32,
    blur: f32,
    refraction: f32,
    has_bumps: u32,
}

impl Glass {
    /// Creates the material with the textures of the map.
    pub(crate) fn new(
        material: &lycan_map::Material,
        glass: lycan_map::Glass,
        textures: &[Handle<Image>],
    ) -> Self {
        let texture = |number: usize| textures[number].clone();
        Glass {
            look: Look {
                tint: Vec4::from_array(material.color).truncate(),
                roughness: material.roughness,
                absorption: glass.absorption,
                blur: glass.blur,
                refraction: glass.refraction,
                has_bumps: u32::from(material.bumps.is_some()),
            },
            color: material.texture.map(texture),
            bumps: material.bumps.map(|bumps| texture(bumps.texture)),
            haze: HAZE,
        }
    }
}

impl Material for Glass {
    fn fragment_shader() -> ShaderRef {
        "embedded://lycan_render/map/materials/glass.wesl".into()
    }

    /// Lets Bevy draw everything else first, because the shader bends the picture of it.
    fn reads_view_transmission_texture(&self) -> bool {
        true
    }

    fn specialize(
        _: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &MeshVertexBufferLayoutRef,
        _: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        blend(descriptor, see_through(BlendComponent::REPLACE));
        Ok(())
    }
}
