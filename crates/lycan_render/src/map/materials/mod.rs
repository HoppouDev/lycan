//! Has the materials of the map, whose shaders are ports of those of the game.

use bevy::pbr::MeshPipelineKey;
use bevy::render::render_resource::{
    BlendComponent, BlendFactor, BlendOperation, BlendState, DepthBiasState,
    RenderPipelineDescriptor,
};

pub(crate) mod face;
pub(crate) mod glass;
pub(crate) mod ground;
pub(crate) mod surface;
pub(crate) mod water;
pub(crate) mod wings;

/// Is the alpha of a pixel that keeps more of its own color, like in `grade.wesl`.
const MARK: f32 = 16384.0;

/// Returns how something blends that light goes through, which keeps the mark of what is behind it.
pub(super) const fn see_through(color: BlendComponent) -> BlendState {
    BlendState {
        color,
        alpha: BlendComponent {
            src_factor: BlendFactor::One,
            dst_factor: BlendFactor::One,
            operation: BlendOperation::Max,
        },
    }
}

/// Leaves out of shadows what is nearer to the sun than they begin, as the game does.
///
/// Bevy would press all of it into the picture instead.
pub(super) fn clip_shadow(descriptor: &mut RenderPipelineDescriptor, key: MeshPipelineKey) {
    if !key.contains(MeshPipelineKey::UNCLIPPED_DEPTH_ORTHO) {
        return;
    }
    descriptor.primitive.unclipped_depth = false;
    if let Some(depth) = &mut descriptor.depth_stencil {
        depth.bias = DepthBiasState {
            constant: -1,
            slope_scale: -1.5,
            clamp: 0.0,
        };
    }
}

/// Lets a material blend like this.
pub(super) fn blend(descriptor: &mut RenderPipelineDescriptor, blend: BlendState) {
    if let Some(fragment) = &mut descriptor.fragment {
        for target in fragment.targets.iter_mut().flatten() {
            target.blend = Some(blend);
        }
    }
}
