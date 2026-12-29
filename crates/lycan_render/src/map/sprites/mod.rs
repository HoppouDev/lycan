//! Shows flat pictures in the air of the map, which the game does with particles.

pub(crate) mod clouds;
pub(crate) mod rain;

use bevy::asset::RenderAssetUsages;
use bevy::camera::primitives::Aabb;
use bevy::camera::visibility::{NoFrustumCulling, RenderLayers};
use bevy::light::NotShadowCaster;
use bevy::math::Vec3A;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::{BlendComponent, BlendFactor, BlendOperation, BlendState};

/// Is a space that has everything in inches, because only the shader knows where sprites are.
const EVERYWHERE: Aabb = Aabb {
    center: Vec3A::ZERO,
    half_extents: Vec3A::splat(1e6),
};
/// Hides what is behind, and leaves alone where the picture has a map at all.
const COVERING: BlendState = BlendState {
    color: BlendComponent {
        src_factor: BlendFactor::SrcAlpha,
        dst_factor: BlendFactor::OneMinusSrcAlpha,
        operation: BlendOperation::Add,
    },
    alpha: BlendComponent {
        src_factor: BlendFactor::Zero,
        dst_factor: BlendFactor::One,
        operation: BlendOperation::Add,
    },
};

/// Returns this many squares, whose corners know the number of theirs instead of their height.
fn squares(count: u32) -> Mesh {
    let corners = [[-0.5, -0.5], [0.5, -0.5], [0.5, 0.5], [-0.5, 0.5]];
    let places = (0..count).flat_map(|i| corners.map(|[x, y]| [x, y, i as f32]));
    let indices = (0..count).flat_map(|i| [0, 1, 2, 0, 2, 3].map(|corner| i * 4 + corner));
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, places.collect::<Vec<_>>())
    .with_inserted_indices(Indices::U32(indices.collect()))
}

/// Returns what sprites on these layers have, besides their squares and their material.
fn sprites(root: Entity, layers: &[usize]) -> impl Bundle {
    (
        EVERYWHERE,
        NoFrustumCulling,
        NotShadowCaster,
        RenderLayers::from_layers(layers),
        ChildOf(root),
    )
}

/// Returns a number from 0 to 1 that looks random, but is always the same for the same input.
fn chance(input: u32) -> f32 {
    let mixed = (input ^ (input >> 15)).wrapping_mul(0x2c1b_3c6d);
    let mixed = (mixed ^ (mixed >> 12)).wrapping_mul(0x297a_2d39);
    (mixed ^ (mixed >> 15)) as f32 / u32::MAX as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chances_are_spread_evenly() {
        let mut counts = [0; 10];
        for input in 0..10_000 {
            counts[(chance(input) * 10.0).min(9.0) as usize] += 1;
        }
        assert!(
            counts.iter().all(|count| (900..1100).contains(count)),
            "{counts:?}"
        );
    }
}
