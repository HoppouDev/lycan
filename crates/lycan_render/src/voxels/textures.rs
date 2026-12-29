//! Keeps voxels on the graphics card.

use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::extract_resource::ExtractResource;
use bevy::render::render_resource::{
    Buffer, BufferDescriptor, BufferUsages, Extent3d, Origin3d, TexelCopyBufferLayout,
    TexelCopyTextureInfo, Texture, TextureAspect, TextureDescriptor, TextureDimension,
    TextureFormat, TextureUsages, TextureView, TextureViewDescriptor,
};
use bevy::render::renderer::{RenderDevice, RenderQueue};
use bytemuck::cast_slice;
use half::f16;

use lycan_volume::{BORDERED, Build, CORNERS, Voxels, place};

/// Is how far apart bricks in a row are uploaded together.
///
/// Starting another upload takes longer than the bricks between them.
const NEAR: usize = 32;
/// Is how many bricks wait before their copies start, which are 64 MB.
///
/// Fewer would start too often on a busy graphics card, and more would take too much memory.
const MOST_WAITING: usize = 32_000;

/// Has what the shader needs to find the voxels.
#[derive(Clone, Debug, ExtractResource, Resource)]
#[extract_app(RenderApp)]
pub struct Textures {
    pub(crate) nodes: Buffer,
    pub(crate) levels: TextureView,
    pub(crate) corners: TextureView,
    /// Counts the uploads, by which a view knows that it has to change.
    pub(crate) build: u32,
    levels_texture: Texture,
    corners_texture: Texture,
}

impl FromWorld for Textures {
    /// Creates textures without any voxels, because the map is drawn together with them.
    fn from_world(world: &mut World) -> Self {
        Textures::empty(UVec3::ONE, size_of::<u32>(), world.resource())
    }
}

impl Textures {
    /// Creates empty textures for voxels.
    pub fn new(voxels: &Voxels, device: &RenderDevice) -> Self {
        Textures::empty(voxels.bricks(), size_of_val(voxels.nodes()), device)
    }

    /// Creates textures with room for this many bricks on each axis, and for so many bytes of nodes.
    fn empty(bricks: UVec3, nodes: usize, device: &RenderDevice) -> Self {
        let texture = |label, side: usize| {
            let size = bricks * side as u32;
            device.create_texture(&TextureDescriptor {
                label: Some(label),
                size: Extent3d {
                    width: size.x,
                    height: size.y,
                    depth_or_array_layers: size.z,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D3,
                format: TextureFormat::R16Float,
                usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
                view_formats: &[],
            })
        };
        let levels = texture("voxel levels", BORDERED);
        let corners = texture("voxel corners", CORNERS);
        Textures {
            nodes: device.create_buffer(&BufferDescriptor {
                label: Some("voxel nodes"),
                size: nodes as u64,
                usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            levels: levels.create_view(&TextureViewDescriptor::default()),
            corners: corners.create_view(&TextureViewDescriptor::default()),
            build: 0,
            levels_texture: levels,
            corners_texture: corners,
        }
    }

    /// Uploads everything that a build changed.
    pub fn update(&mut self, voxels: &Voxels, build: &Build, queue: &RenderQueue) {
        self.build += 1;
        for nodes in &build.nodes {
            let start = nodes.start * size_of::<u32>();
            let nodes = &voxels.nodes()[nodes.clone()];
            queue.write_buffer(&self.nodes, start as u64, cast_slice(nodes));
        }
        let row = voxels.bricks().x as usize;
        let mut waiting = 0;
        for bricks in (build.changed).chunk_by(|a, b| a / row == b / row && b - a <= NEAR) {
            let count = bricks[bricks.len() - 1] - bricks[0] + 1;
            let at = place(bricks[0], voxels.bricks()).as_uvec3();
            for (texture, values) in [
                (&self.levels_texture, voxels.levels()),
                (&self.corners_texture, voxels.corners()),
            ] {
                write(queue, texture, voxels.bricks(), values, at, count as u32);
            }
            waiting += count;
            if waiting > MOST_WAITING {
                queue.submit([]);
                waiting = 0;
            }
        }
    }
}

/// Uploads a row of `count` bricks that starts at the brick `at`.
///
/// `values` has all `bricks` of the texture.
fn write(
    queue: &RenderQueue,
    texture: &Texture,
    bricks: UVec3,
    values: &[f16],
    at: UVec3,
    count: u32,
) {
    let side = texture.width() / bricks.x;
    let [width, height, _] = (bricks * side).to_array();
    let [x, y, z] = (at * side).to_array();
    let size = UVec3::new(count, 1, 1) * side;
    // Uploading from the whole texture would reserve memory for everything in between.
    let mut packed: Vec<f16> = Vec::with_capacity(size.element_product() as usize);
    for z in z..z + size.z {
        for y in y..y + size.y {
            let start = x as usize + width as usize * (y as usize + height as usize * z as usize);
            packed.extend_from_slice(&values[start..start + size.x as usize]);
        }
    }
    queue.write_texture(
        TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: Origin3d { x, y, z },
            aspect: TextureAspect::All,
        },
        cast_slice(&packed),
        TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(size.x * size_of::<f16>() as u32),
            rows_per_image: Some(size.y),
        },
        Extent3d {
            width: size.x,
            height: size.y,
            depth_or_array_layers: size.z,
        },
    );
}
