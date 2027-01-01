//! Has the material for the painted ground of a map.

use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError,
};
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;
use lycan_map::{Layer, Print};

use super::clip_shadow;
use crate::map::contact::CONTACT;
use crate::map::prints::PRINTS;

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
    #[storage(19, read_only)]
    prints: Handle<ShaderBuffer>,
    #[texture(20)]
    #[sampler(29)]
    paw_colors: Option<Handle<Image>>,
    #[texture(21)]
    paw_bumps: Option<Handle<Image>>,
    #[texture(22)]
    paw_heights: Option<Handle<Image>>,
    #[texture(23)]
    paw_shades: Option<Handle<Image>>,
    #[texture(24)]
    shoe_colors: Option<Handle<Image>>,
    #[texture(25)]
    shoe_bumps: Option<Handle<Image>>,
    #[texture(26)]
    shoe_heights: Option<Handle<Image>>,
    #[texture(27)]
    shoe_shades: Option<Handle<Image>>,
    #[uniform(28)]
    feet: Feet,
    #[texture(30)]
    contact: Handle<Image>,
}

/// Has what the shader needs to know about prints of bare feet and of shoes.
#[derive(Clone, Copy, Debug, ShaderType)]
struct Feet {
    /// Are the width and the length in inches, how deep each looks, and how much of its color mixes with the ground.
    ///
    /// Those that can't be shown have no size.
    shapes: [Vec4; 2],
    /// Are the roughness, how much it is like metal, and how much light arrives in dark corners.
    shades: [Vec4; 2],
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
    /// `prints` are what bare feet and shoes leave.
    pub(crate) fn new(
        layers: &[Layer; LAYERS],
        prints: &[Option<Print>; 2],
        sharpness: Option<f32>,
        cover: Handle<Image>,
        textures: &[Handle<Image>],
    ) -> Self {
        let color = |i: usize| textures[layers[i].colors].clone();
        let bumps = |i: usize| textures[layers[i].bumps].clone();
        let of_print = |i: usize, texture: fn(&Print) -> Option<usize>| {
            Some(textures[texture(prints[i].as_ref()?)?].clone())
        };
        let shape = |print: Option<Print>| {
            print.map_or(Vec4::ZERO, |print| {
                let [width, length] = print.size;
                vec4(width, length, print.depth, print.strength)
            })
        };
        let shade = |print: Option<Print>| {
            print.map_or(Vec4::ZERO, |print| {
                Vec3::from_array(print.shade).extend(0.0)
            })
        };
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
            prints: PRINTS,
            contact: CONTACT,
            paw_colors: of_print(0, |print| Some(print.colors)),
            paw_bumps: of_print(0, |print| Some(print.bumps)),
            paw_heights: of_print(0, |print| Some(print.heights)),
            paw_shades: of_print(0, |print| print.shades),
            shoe_colors: of_print(1, |print| Some(print.colors)),
            shoe_bumps: of_print(1, |print| Some(print.bumps)),
            shoe_heights: of_print(1, |print| Some(print.heights)),
            shoe_shades: of_print(1, |print| print.shades),
            feet: Feet {
                shapes: prints.map(shape),
                shades: prints.map(shade),
            },
        }
    }
}

impl Material for Painted {
    fn fragment_shader() -> ShaderRef {
        "embedded://lycan_render/map/materials/ground.wesl".into()
    }

    fn specialize(
        _: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &MeshVertexBufferLayoutRef,
        key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        clip_shadow(descriptor, key.mesh_key);
        Ok(())
    }
}
