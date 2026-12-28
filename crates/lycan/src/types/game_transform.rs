//! Mirrors where an object is.

use std::mem::offset_of;

use mat::Ptr64;
use mat::bytemuck::{Pod, Zeroable};

use super::game_object::GameObject;
use super::mirror::Mirror;
use super::transform::Transform;

/// Tells where a [`GameObject`] is.
///
/// The local transforms are relative to the parent, and to the world for an object right below the scene.
/// The world transforms are only cached for other objects, and unset until the game needs them again after a move.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
#[bytemuck(crate = "mat::bytemuck")]
pub(crate) struct GameTransform {
    pub(crate) class: Ptr64,
    pub(crate) game_object: Ptr64<GameObject>,
    /// References `TransformProxy`.
    pub(crate) proxy: Ptr64,
    /// References `Action`.
    pub(crate) on_proxy_changed_internal: Ptr64,
    /// References `InterpolationBuffer<TransformState>`.
    pub(crate) network_transform_buffer: Ptr64,
    /// References `InterpolationBuffer<Vector3State>`.
    pub(crate) position_buffer: Ptr64,
    /// References `InterpolationBuffer<RotationState>`.
    pub(crate) rotation_buffer: Ptr64,
    /// References `InterpolationBuffer<Vector3State>`.
    pub(crate) scale_buffer: Ptr64,
    /// References `InterpolationSystem`.
    pub(crate) interpolation_system: Ptr64,
    /// References `Action`.
    pub(crate) on_transform_changed: Ptr64,
    /// References `Action<GameTransform>`.
    pub(crate) on_transform_changed_internal: Ptr64,
    pub(crate) inside_change_callback: u8,
    pub(crate) has_position_set: u8,
    pub(crate) interpolate: u8,
    _pad0: u8,
    pub(crate) has_world_cached: u8,
    _pad1: [u8; 3],
    pub(crate) world_cached: Transform,
    pub(crate) has_world_interp_cached: u8,
    _pad2: [u8; 3],
    pub(crate) world_interp_cached: Transform,
    /// Is the smoothed one that gets drawn.
    pub(crate) interpolated_local: Transform,
    /// Is the latest one set, which the drawn one moves to.
    pub(crate) target_local: Transform,
    _pad3: [u8; 4],
}

impl Mirror for GameTransform {
    const FIELDS: &[(&str, usize)] = &[
        ("GameObject", offset_of!(Self, game_object)),
        ("_positionBuffer", offset_of!(Self, position_buffer)),
        (
            "InterpolationSystem",
            offset_of!(Self, interpolation_system),
        ),
        ("_hasPositionSet", offset_of!(Self, has_position_set)),
        ("_worldCached", offset_of!(Self, has_world_cached)),
        (
            "_worldInterpCached",
            offset_of!(Self, has_world_interp_cached),
        ),
        (
            "_interpolatedLocal.Position._vec.X",
            offset_of!(Self, interpolated_local),
        ),
        (
            "_targetLocal.Position._vec.X",
            offset_of!(Self, target_local),
        ),
    ];
}
