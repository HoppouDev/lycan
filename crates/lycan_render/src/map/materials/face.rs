//! Has the material for the faces of characters, whose shader is a port of that of the game.

use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, BlendState, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError,
};
use bevy::shader::ShaderRef;
use lycan_map::Tile;

use super::{blend, see_through};
use crate::map::haze::HAZE;

/// Is how many meters nearer a face counts than it is, which is enough to be drawn after the lenses before it.
///
/// The game sorts by the space of whole models, and that of a body always has the glasses in it.
const AFTER_LENSES: f32 = 0.2;

/// Is a face, which lies on the skin and is only seen where one of its pictures is.
#[derive(Asset, AsBindGroup, Clone, Debug, TypePath)]
pub(crate) struct Face {
    #[uniform(0)]
    look: Look,
    #[sampler(1)]
    #[texture(2)]
    eyes: Handle<Image>,
    #[texture(3)]
    eye_mask: Handle<Image>,
    #[texture(4)]
    irises: Handle<Image>,
    #[texture(5)]
    extra: Handle<Image>,
    #[texture(6)]
    mouth: Handle<Image>,
    #[texture(7)]
    eyebrows: Handle<Image>,
    /// Says where it reflects the sun, which is everywhere without a texture.
    #[texture(8)]
    shine: Option<Handle<Image>>,
    #[texture(9, dimension = "3d")]
    #[sampler(10)]
    haze: Handle<Image>,
}

/// Has the values of [`lycan_map::Face`] in the form that shaders need.
#[derive(Clone, Copy, Debug, ShaderType)]
struct Look {
    /// Are where each picture starts in its sheet and how large it is, in the order of the bindings.
    tiles: [Vec4; 6],
    iris_color: Vec3,
    extra_weight: f32,
    eyebrow_color: Vec3,
    threshold: f32,
    extra_color: Vec3,
    smoothness: f32,
    /// Are how often the mask repeats, the strength and the power of what it reflects.
    shine: Vec3,
    roughness: f32,
}

impl Face {
    /// Creates the material with these textures.
    pub(crate) fn new(
        material: &lycan_map::Material,
        face: &lycan_map::Face,
        textures: &[Handle<Image>],
    ) -> Self {
        let pictures = &face.pictures;
        let tiles = [
            pictures.eyes,
            pictures.eye_mask,
            pictures.irises,
            pictures.extra,
            pictures.mouth,
            pictures.eyebrows,
        ];
        let [eyes, eye_mask, irises, extra, mouth, eyebrows] =
            tiles.map(|tile: Tile| textures[tile.sheet].clone());
        let shine = material.shine;
        Face {
            look: Look {
                tiles: tiles.map(
                    |Tile {
                         corner: [x, y],
                         size: [z, w],
                         ..
                     }| vec4(x, y, z, w),
                ),
                iris_color: face.iris_color.into(),
                extra_weight: face.extra_weight,
                eyebrow_color: face.eyebrow_color.into(),
                threshold: face.threshold,
                extra_color: face.extra_color.into(),
                smoothness: face.smoothness,
                shine: shine.map_or(Vec3::ONE, |shine| {
                    vec3(shine.repeats, shine.strength, shine.power)
                }),
                roughness: material.roughness,
            },
            eyes,
            eye_mask,
            irises,
            extra,
            mouth,
            eyebrows,
            shine: shine.and_then(|shine| Some(textures[shine.mask?].clone())),
            haze: HAZE,
        }
    }
}

impl Material for Face {
    fn fragment_shader() -> ShaderRef {
        "embedded://lycan_render/map/materials/face.wesl".into()
    }

    fn depth_bias(&self) -> f32 {
        AFTER_LENSES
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
