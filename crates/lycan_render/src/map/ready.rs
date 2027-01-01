//! Turns a map into what Bevy needs, which takes too long for a system.

use std::iter;

use bevy::asset::RenderAssetUsages;
use bevy::image::{
    ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor, ToExtents,
};
use bevy::math::Affine3A;
use bevy::mesh::morph::MorphAttributes;
use bevy::mesh::{
    Indices, MeshAttributeCompressionFlags, MeshCompressionArgs, PrimitiveTopology,
    VertexAttributeValues,
};
use bevy::prelude::*;
use bevy::render::render_resource::{
    Extent3d, TextureDataOrder, TextureDimension, TextureFormat, TextureViewDescriptor,
    TextureViewDimension,
};
use lycan_map::{Keeper, Light, Soil, Weather};
use lycan_recording::METERS;

use super::heights::Heights;
use super::materials::ground::LAYERS;

/// Is a map in the form that Bevy needs.
#[derive(Debug)]
pub struct Ready {
    pub(super) images: Vec<Image>,
    pub(super) materials: Vec<lycan_map::Material>,
    pub(super) shapes: Vec<Shape>,
    pub(super) copies: Vec<Standing>,
    /// Are the things to which the copies belong.
    pub(super) objects: Vec<lycan_map::Object>,
    pub(super) ground: Option<Ground>,
    /// Is where one can walk in meters.
    pub(super) low: Vec3,
    pub(super) high: Vec3,
    pub(super) light: Light,
    /// Is the number of the texture of the sky.
    pub(super) sky: Option<usize>,
    /// Are the pictures that surfaces reflect.
    pub(super) probes: Vec<lycan_map::Probe>,
    pub(super) dandelions: Vec<Affine3A>,
    pub(super) keepers: Vec<Keeper>,
    pub(super) weather: Option<Weather>,
    /// Is where rain ends.
    pub(super) heights: Heights,
}

/// Is something that stands on the map.
#[derive(Debug)]
pub(super) struct Shape {
    /// Has the mesh for each distance, and from how many inches on it is used.
    pub(super) forms: Vec<(Mesh, f32)>,
    /// Is the number of its material.
    pub(super) material: usize,
}

/// Is a shape at a place.
#[derive(Clone, Debug)]
pub(super) struct Standing {
    /// Is the number of the shape.
    pub(super) shape: usize,
    /// Is in inches with z up.
    pub(super) place: Transform,
    /// Is the number of its object, if it has one.
    pub(super) object: Option<usize>,
    /// Says whether it is only in the way of a camera that looks at the map from outside.
    pub(super) is_outside: bool,
    /// Says whether it throws a shadow, if its material does.
    pub(super) casts_shadow: bool,
}

/// Is the painted ground of a map.
#[derive(Debug)]
pub(super) struct Ground {
    pub(super) tiles: Vec<Mesh>,
    /// Says how much of each layer is where.
    pub(super) cover: Image,
    pub(super) layers: [lycan_map::Layer; LAYERS],
    /// Is how sharply layers meet, if they do not only fade.
    pub(super) sharpness: Option<f32>,
    /// Are what bare feet and shoes leave.
    pub(super) prints: [Option<lycan_map::Print>; 2],
    /// Says where feet leave prints.
    pub(super) soil: Option<Soil>,
}

impl Ready {
    /// Prepares a map.
    pub fn new(map: lycan_map::Map) -> Self {
        let copies = map.placements.iter().map(|copy| Standing {
            shape: copy.shape,
            place: Transform {
                translation: copy.place,
                rotation: copy.turn,
                scale: copy.scale,
            },
            object: copy.object,
            is_outside: copy.is_outside,
            casts_shadow: copy.casts_shadow,
        });
        // The lowest place becomes the one farthest to the south.
        let [low, high] = [map.area.low, map.area.high];
        let heights = Heights::of(&map);
        let mut images: Vec<_> = map.textures.into_iter().map(image).collect();
        // The game shows each pixel of a cloud as it is.
        if let Some(clouds) = map.weather.as_ref().and_then(|weather| weather.clouds) {
            images[clouds.picture].sampler = ImageSampler::nearest();
        }
        Ready {
            materials: map.materials,
            copies: copies.collect(),
            objects: map.objects,
            low: vec3(low.x, low.z, -high.y) * METERS,
            high: vec3(high.x, high.z, -low.y) * METERS,
            light: map.light,
            sky: map.sky,
            probes: map.probes,
            dandelions: map.dandelions,
            keepers: map.keepers,
            weather: map.weather,
            heights,
            images,
            shapes: map
                .shapes
                .into_iter()
                .map(|shape| {
                    let far = shape.far.into_iter().map(|far| (mesh(far.mesh), far.from));
                    Shape {
                        forms: iter::once((mesh(shape.mesh), 0.0)).chain(far).collect(),
                        material: shape.material,
                    }
                })
                .collect(),
            ground: map
                .ground
                .filter(|ground| !ground.layers().is_empty())
                .map(Ground::new),
        }
    }
}

impl Ground {
    fn new(ground: lycan_map::Ground) -> Self {
        // No map has more textures than the shader knows, and others would look like the last one.
        let layer = |i: usize| ground.layers()[i.min(ground.layers().len() - 1)];
        let layers = std::array::from_fn(layer);
        let cover = ground.cover().iter().flat_map(|cover| cover.to_le_bytes());
        let (side, sharpness) = (ground.side(), ground.sharpness());
        let cover = cover.collect();
        let prints = *ground.prints();
        let (tiles, soil) = ground.into_parts();
        Ground {
            layers,
            sharpness,
            prints,
            soil: Some(soil),
            cover: Image::new(
                UVec2::splat(side).to_extents(),
                TextureDimension::D2,
                cover,
                TextureFormat::R32Uint,
                RenderAssetUsages::RENDER_WORLD,
            ),
            tiles: tiles.into_iter().map(mesh).collect(),
        }
    }
}

/// Returns a texture for Bevy, which repeats and stays sharp at flat angles.
pub(super) fn image(texture: lycan_map::Texture) -> Image {
    let pixels = *texture.pixels();
    let [width, height] = pixels.size;
    let format = match pixels.format {
        lycan_map::Format::Bc1 => TextureFormat::Bc1RgbaUnormSrgb,
        lycan_map::Format::Bc3 => TextureFormat::Bc3RgbaUnormSrgb,
        lycan_map::Format::Bc4 => TextureFormat::Bc4RUnorm,
        lycan_map::Format::Bc6h => TextureFormat::Bc6hRgbUfloat,
        lycan_map::Format::Bc7 => TextureFormat::Bc7RgbaUnormSrgb,
        lycan_map::Format::Rgba8 => TextureFormat::Rgba8UnormSrgb,
    };
    let format = match pixels.content {
        lycan_map::Content::Colors => format,
        lycan_map::Content::Numbers => format.remove_srgb_suffix(),
    };
    let size = Extent3d {
        width,
        height,
        depth_or_array_layers: pixels.layout.pictures(),
    };
    let mut image = Image::new_uninit(
        size,
        TextureDimension::D2,
        format,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.data = Some(texture.into_data());
    image.data_order = TextureDataOrder::MipMajor;
    image.texture_descriptor.mip_level_count = pixels.levels;
    if pixels.layout == lycan_map::Layout::Cube {
        image.texture_view_descriptor = Some(TextureViewDescriptor {
            dimension: Some(TextureViewDimension::Cube),
            ..default()
        });
    }
    let repeat = ImageAddressMode::Repeat;
    let linear = ImageFilterMode::Linear;
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: repeat,
        address_mode_v: repeat,
        mag_filter: linear,
        min_filter: linear,
        mipmap_filter: linear,
        anisotropy_clamp: 4,
        ..default()
    });
    image
}

/// Returns a mesh for Bevy in a form that takes little memory.
pub(super) fn mesh(from: lycan_map::Mesh) -> Mesh {
    packed(unpacked(from))
}

/// Packs everything that stays the same in the picture, which weak graphics cards read faster.
///
/// Places and those in the texture need all of their digits.
pub(super) fn packed(mut mesh: Mesh) -> Mesh {
    use MeshAttributeCompressionFlags as Flags;
    let how = MeshCompressionArgs {
        compress_attributes: Flags::COMPRESS_NORMAL | Flags::COMPRESS_TANGENT,
        compress_indices: false,
        ..MeshCompressionArgs::regular()
    };
    if let Err(e) = mesh.compress_mesh(&how) {
        warn!("A mesh stays larger than it has to be: {e:?}");
    }
    mesh
}

/// Returns a mesh for Bevy with all of its numbers, which its bounds need.
pub(super) fn unpacked(from: lycan_map::Mesh) -> Mesh {
    let (corners, indices) = from.into_parts();
    let places: Vec<[f32; 3]> = corners
        .positions
        .iter()
        .map(|place| place.to_array())
        .collect();
    let normals: Vec<[f32; 3]> = corners
        .normals
        .iter()
        .map(|normal| normal.to_array())
        .collect();
    let uvs: Vec<[f32; 2]> = corners.uvs.iter().map(|uv| uv.to_array()).collect();
    let indices = match corners.positions.len() <= usize::from(u16::MAX) {
        true => Indices::U16(indices.iter().map(|index| *index as u16).collect()),
        false => Indices::U32(indices),
    };
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, places)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
    .with_inserted_indices(indices);
    if !corners.tangents.is_empty() {
        let tangents = corners.tangents.iter().map(|tangent| tangent.to_array());
        mesh.insert_attribute(Mesh::ATTRIBUTE_TANGENT, tangents.collect::<Vec<_>>());
    }
    if !corners.colors.is_empty() {
        let colors = corners.colors.iter().map(|color| color.to_array());
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors.collect::<Vec<_>>());
    }
    if !corners.bones.is_empty() {
        let bones = VertexAttributeValues::Uint16x4(corners.bones);
        mesh.insert_attribute(Mesh::ATTRIBUTE_JOINT_INDEX, bones);
        mesh.insert_attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT, corners.weights);
    }
    if !corners.morphs.is_empty() {
        let changes = corners.morphs.iter().flatten();
        let changes =
            changes.map(|[place, normal]| MorphAttributes::new(*place, *normal, Vec3::ZERO));
        mesh.set_morph_targets(changes.collect());
    }
    mesh
}
