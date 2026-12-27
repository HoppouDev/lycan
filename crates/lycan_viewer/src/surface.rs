//! Has the material for everything on the map but its ground and its water.

use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, Face, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError,
};
use bevy::shader::ShaderRef;

const SHADER: &str = "embedded://lycan_viewer/render/surface.wesl";

/// Is how something on the map looks.
#[derive(Asset, AsBindGroup, Clone, Debug, TypePath)]
#[bind_group_data(Sides)]
pub(crate) struct Surface {
    #[uniform(0)]
    look: Look,
    /// Is white without a texture.
    #[sampler(1)]
    #[texture(2)]
    colors: Option<Handle<Image>>,
    sides: Sides,
}

/// Has values in the form that shaders need.
#[derive(Clone, Copy, Debug, ShaderType)]
struct Look {
    /// Is multiplied with the texture, and says how much it covers.
    color: Vec4,
    /// Is how much a pixel of the texture has to cover to be seen at all.
    least: f32,
    /// Is 1 for a surface that reflects light, and else 0.
    shine: f32,
}

/// Says from where a surface can be seen.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) enum Sides {
    Front,
    Both,
}

impl From<&Surface> for Sides {
    fn from(surface: &Surface) -> Self {
        surface.sides
    }
}

impl Surface {
    /// Creates the material with the textures of the map.
    pub(crate) fn new(material: &lycan_map::Material, textures: &[Handle<Image>]) -> Self {
        Surface {
            look: Look {
                color: Vec4::from_array(material.color),
                least: material.cutout.unwrap_or(0.0),
                shine: f32::from(material.is_shiny),
            },
            colors: material.texture.map(|texture| textures[texture].clone()),
            sides: match material.is_two_sided {
                true => Sides::Both,
                false => Sides::Front,
            },
        }
    }
}

impl Material for Surface {
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn prepass_fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        match self.look {
            Look { least, .. } if least > 0.0 => AlphaMode::Mask(least),
            Look { color, .. } if color.w < 1.0 => AlphaMode::Blend,
            _ => AlphaMode::Opaque,
        }
    }

    fn specialize(
        _: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &MeshVertexBufferLayoutRef,
        key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = match key.bind_group_data {
            Sides::Front => Some(Face::Back),
            Sides::Both => None,
        };
        Ok(())
    }
}
