//! Has the material for the painted ground of a map.

use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError,
};
use bevy::shader::ShaderRef;
use lycan_map::Layer;

/// Is how many textures the shader has room for.
pub(crate) const LAYERS: usize = 8;

/// Is the material of the painted ground.
#[derive(Asset, AsBindGroup, Clone, Debug, TypePath)]
pub(crate) struct Painted {
    #[uniform(0)]
    paint: Paint,
    #[texture(1, sample_type = "u_int")]
    cover: Handle<Image>,
    #[sampler(2)]
    #[texture(3)]
    color_0: Handle<Image>,
    #[texture(4)]
    color_1: Handle<Image>,
    #[texture(5)]
    color_2: Handle<Image>,
    #[texture(6)]
    color_3: Handle<Image>,
    #[texture(7)]
    color_4: Handle<Image>,
    #[texture(8)]
    color_5: Handle<Image>,
    #[texture(9)]
    color_6: Handle<Image>,
    #[texture(10)]
    color_7: Handle<Image>,
    #[texture(11)]
    bumps_0: Handle<Image>,
    #[texture(12)]
    bumps_1: Handle<Image>,
    #[texture(13)]
    bumps_2: Handle<Image>,
    #[texture(14)]
    bumps_3: Handle<Image>,
    #[texture(15)]
    bumps_4: Handle<Image>,
    #[texture(16)]
    bumps_5: Handle<Image>,
    #[texture(17)]
    bumps_6: Handle<Image>,
    #[texture(18)]
    bumps_7: Handle<Image>,
}

/// Has what the shader needs to know about each layer of the ground.
#[derive(Clone, Copy, Debug, ShaderType)]
struct Paint {
    /// Are how often each layer repeats, how flat its bumps are, and how high.
    layers: [Vec4; LAYERS],
    /// Is how sharply layers meet, or below 0 if they only fade.
    sharpness: f32,
}

impl Painted {
    /// Creates the material with the textures of the map.
    ///
    /// `cover` says where each layer is, and `sharpness` how sharply they meet, if they do not only fade.
    pub(crate) fn new(
        layers: &[Layer; LAYERS],
        sharpness: Option<f32>,
        cover: Handle<Image>,
        textures: &[Handle<Image>],
    ) -> Self {
        let color = |i: usize| textures[layers[i].colors].clone();
        let bumps = |i: usize| textures[layers[i].bumps].clone();
        Painted {
            paint: Paint {
                layers: layers.map(|layer| vec4(layer.repeats, layer.flatness, layer.height, 0.0)),
                sharpness: sharpness.unwrap_or(-1.0),
            },
            cover,
            color_0: color(0),
            color_1: color(1),
            color_2: color(2),
            color_3: color(3),
            color_4: color(4),
            color_5: color(5),
            color_6: color(6),
            color_7: color(7),
            bumps_0: bumps(0),
            bumps_1: bumps(1),
            bumps_2: bumps(2),
            bumps_3: bumps(3),
            bumps_4: bumps(4),
            bumps_5: bumps(5),
            bumps_6: bumps(6),
            bumps_7: bumps(7),
        }
    }
}

impl Material for Painted {
    fn fragment_shader() -> ShaderRef {
        "embedded://lycan_viewer/render/map/materials/ground.wesl".into()
    }

    fn specialize(
        _: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &MeshVertexBufferLayoutRef,
        _: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        // Shadows end where `reach` in `light.rs` says.
        descriptor.primitive.unclipped_depth = false;
        Ok(())
    }
}
