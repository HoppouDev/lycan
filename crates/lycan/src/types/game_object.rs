//! Mirrors the objects that a scene consists of.
//!
//! A `sync` field holds the delegates that the compiler adds for `[Sync]` properties, two for each.

use std::mem::offset_of;

use mat::Ptr64;
use mat::bytemuck::{Pod, Zeroable};

use super::game_transform::GameTransform;
use super::guid::Guid;
use super::mirror::Mirror;
use super::network_object::NetworkObject;
use super::transform::Transform;

/// Holds a name, a place and components.
///
/// `Scene` derives from it, so the `parent` of a root object is the scene.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
#[bytemuck(crate = "mat::bytemuck")]
pub(crate) struct GameObject {
    pub(crate) class: Ptr64,
    pub(crate) clone_original: Ptr64<GameObject>,
    /// References `Scene`.
    pub(crate) scene: Ptr64,
    pub(crate) game_transform: Ptr64<GameTransform>,
    /// References `string`.
    pub(crate) name: Ptr64,
    /// References `CancellationTokenSource`.
    pub(crate) enabled_token_source: Ptr64,
    /// References `ComponentList`.
    pub(crate) components: Ptr64,
    pub(crate) parent: Ptr64<GameObject>,
    /// References `List<GameObject>`.
    pub(crate) children: Ptr64,
    /// References `DebugOverlaySystem`.
    pub(crate) debug_overlay_sytem: Ptr64,
    /// References `GameObjectHandle`.
    pub(crate) handle: Ptr64,
    /// References `GameObjectHandle`.
    pub(crate) cached_handle: Ptr64,
    /// References `Gizmo.SceneSettings`.
    pub(crate) handle_settings: Ptr64,
    /// References `List<Component>`.
    pub(crate) gizmo_components: Ptr64,
    pub(crate) net: Ptr64<NetworkObject>,
    /// References `Component.INetworkVisible`.
    pub(crate) network_visibility: Ptr64,
    pub(crate) network_root: Ptr64<GameObject>,
    /// References `NetworkAccessor`.
    pub(crate) network_access: Ptr64,
    pub(crate) sync: [Ptr64; 6],
    /// References `string`.
    pub(crate) map_source: Ptr64,
    /// References `PrefabInstanceData`.
    pub(crate) prefab_instance_data: Ptr64,
    /// References `GameTags`.
    pub(crate) tags: Ptr64,
    pub(crate) human_readable_id: i32,
    pub(crate) flags: i32,
    pub(crate) pending_loads: i32,
    pub(crate) handle_gen: i32,
    pub(crate) network_mode: i32,
    pub(crate) owner_transfer: i32,
    pub(crate) network_orphaned: i32,
    pub(crate) network_flags: i32,
    pub(crate) enabled: u8,
    pub(crate) destroying: u8,
    pub(crate) destroyed: u8,
    pub(crate) terminated: u8,
    pub(crate) handle_built: u8,
    pub(crate) has_gizmo_handle: u8,
    pub(crate) always_transmit: u8,
    pub(crate) network_interpolation: u8,
    pub(crate) is_network_culled: u8,
    pub(crate) remove_after_deserialization_refresh: u8,
    _pad0: [u8; 6],
    pub(crate) task_is_valid: u8,
    _pad1: [u8; 7],
    /// References `CancellationTokenSource`.
    pub(crate) task_cancellation_source: Ptr64,
    pub(crate) id: Guid,
    pub(crate) has_pending_nested_mapping_id: u8,
    _pad2: [u8; 3],
    pub(crate) pending_nested_mapping_id: Guid,
    pub(crate) pending_is_refreshing: u8,
    pub(crate) pending_is_network_refresh: u8,
    pub(crate) pending_from_host: u8,
    pub(crate) pending_clear_absent_fields: u8,
    pub(crate) pending_has_transform_override: u8,
    _pad3: [u8; 3],
    pub(crate) pending_transform_override: Transform,
    pub(crate) pending_disable_scripts: u8,
    _pad4: [u8; 3],
}

impl Mirror for GameObject {
    const FIELDS: &[(&str, usize)] = &[
        ("Scene", offset_of!(Self, scene)),
        ("_gameTransform", offset_of!(Self, game_transform)),
        ("_name", offset_of!(Self, name)),
        ("_parent", offset_of!(Self, parent)),
        ("Children", offset_of!(Self, children)),
        ("Tags", offset_of!(Self, tags)),
        ("Flags", offset_of!(Self, flags)),
        ("_enabled", offset_of!(Self, enabled)),
        ("Task._isValid", offset_of!(Self, task_is_valid)),
        ("_id._a", offset_of!(Self, id)),
        (
            "_pendingDeserializeOptions.DisableScripts",
            offset_of!(Self, pending_disable_scripts),
        ),
    ];
}
