//! Mirrors objects of s&box and its sandbox gamemode as they lie in memory.
//!
//! .NET picks the order of fields itself, so a game update can move them.
//! `cargo test -- --ignored` compares these structs with the running game.
//! A `sync` field holds the delegates that the compiler adds for `[Sync]` properties, two for each.

use std::mem::offset_of;

use glam::Vec3;
use mat::Ptr64;
use mat::bytemuck::{Pod, Zeroable};

use super::mirror::Mirror;
use super::network::NetworkObject;
use super::transform::{Angles, Rotation, Transform};

/// Identifies an object or component.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Pod, Zeroable)]
#[bytemuck(crate = "mat::bytemuck")]
pub(crate) struct Guid(pub(crate) [u8; 16]);

/// Counts down to a moment of game time, in seconds.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
#[bytemuck(crate = "mat::bytemuck")]
pub(crate) struct TimeUntil {
    pub(crate) time: f64,
    pub(crate) start_time: f64,
}

/// Starts every component, before the fields of the class that derives from it.
// It is packed because .NET puts the next field right behind the last one here.
#[repr(C, packed(4))]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
#[bytemuck(crate = "mat::bytemuck")]
pub(crate) struct Component {
    pub(crate) class: Ptr64,
    /// References `Component`.
    pub(crate) clone_original: Ptr64,
    pub(crate) game_object: Ptr64<GameObject>,
    /// References `Action`.
    pub(crate) on_component_update: Ptr64,
    /// References `Action`.
    pub(crate) on_component_fixed_update: Ptr64,
    /// References `Action`.
    pub(crate) on_component_enabled: Ptr64,
    /// References `Action`.
    pub(crate) on_component_start: Ptr64,
    /// References `Action`.
    pub(crate) on_component_disabled: Ptr64,
    /// References `Action`.
    pub(crate) on_component_destroy: Ptr64,
    /// References `List<Doo.RunContext>`.
    pub(crate) doos: Ptr64,
    /// References `Dictionary<string, IInterpolatedSyncVar>`.
    pub(crate) interpolated_vars: Ptr64,
    /// References `TickProfileScopes`.
    pub(crate) tick_profile_scopes: Ptr64,
    /// References `JsonObject`.
    pub(crate) json_data: Ptr64,
    pub(crate) flags: i32,
    pub(crate) is_initialized: u8,
    pub(crate) enabled_state: u8,
    pub(crate) enabled: u8,
    pub(crate) on_enabled: u8,
    pub(crate) dirty: u8,
    pub(crate) clear_absent_fields: u8,
    pub(crate) start_called: u8,
    _pad0: u8,
    pub(crate) id: Guid,
}

/// Adds what the sandbox gamemode needs to know about a player.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
#[bytemuck(crate = "mat::bytemuck")]
pub(crate) struct Player {
    pub(crate) component: Component,
    pub(crate) seated_camera_distance: f32,
    /// References `ISitTarget`.
    pub(crate) cached_seat: Ptr64,
    /// References `List<BaseCombatWeapon>`.
    pub(crate) seated_weapons: Ptr64,
    /// References `List<(double Time, Rotation Facing)>`.
    pub(crate) view_model_look_history: Ptr64,
    pub(crate) driving: Ptr64<GameObject>,
    pub(crate) drive_target: Ptr64<GameObject>,
    pub(crate) driven: Ptr64<GameObject>,
    pub(crate) drive_released: Ptr64<GameObject>,
    /// References `DriveToolInfo`.
    pub(crate) drive_info: Ptr64,
    pub(crate) sync_drive: [Ptr64; 16],
    /// References `string`.
    pub(crate) physgun_color: Ptr64,
    /// References `string`.
    pub(crate) physgun_pull_color: Ptr64,
    pub(crate) sync_physgun: [Ptr64; 4],
    pub(crate) controller: Ptr64<PlayerController>,
    pub(crate) body: Ptr64<GameObject>,
    /// References `PlayerData`, which is a component that outlives the player.
    pub(crate) player_data: Ptr64<Component>,
    /// References `NetDictionary<string, float>`.
    pub(crate) action_amounts: Ptr64,
    /// References `string`.
    pub(crate) npc_weapon: Ptr64,
    /// References `SoundHandle`.
    pub(crate) dmg_sound: Ptr64,
    pub(crate) sync_state: [Ptr64; 16],
    pub(crate) view_model_drop_time: f64,
    pub(crate) seated_camera_height: f32,
    pub(crate) seated_camera_position_speed: f32,
    pub(crate) seated_camera_velocity_scale: f32,
    pub(crate) min_camera_distance: f32,
    pub(crate) smoothed_distance: f32,
    pub(crate) view_model_stride_distance: f32,
    pub(crate) airborne_fall_speed: f32,
    pub(crate) landing_roll: f32,
    pub(crate) landing_roll_velocity: f32,
    pub(crate) view_model_drop: f32,
    pub(crate) view_model_drop_velocity: f32,
    pub(crate) view_model_tilt: f32,
    pub(crate) view_model_tilt_velocity: f32,
    pub(crate) view_model_tilt_push: f32,
    pub(crate) view_model_fall_speed: f32,
    pub(crate) view_model_grounded: f32,
    pub(crate) drive_distance: f32,
    pub(crate) health: f32,
    pub(crate) max_health: f32,
    pub(crate) armour: f32,
    pub(crate) max_armour: f32,
    pub(crate) seat_camera_initialized: u8,
    pub(crate) first_person_anim_before_seat: u8,
    pub(crate) view_model_was_on_ground: u8,
    pub(crate) wants_drive_physics: u8,
    pub(crate) drive_flying: u8,
    pub(crate) drive_hands_off: u8,
    pub(crate) drive_physics: u8,
    pub(crate) drive_was_held: u8,
    pub(crate) drive_hints_hidden: u8,
    pub(crate) is_noclipping: u8,
    pub(crate) removing_out_of_bounds: u8,
    pub(crate) dying: u8,
    pub(crate) seated_angles: Angles,
    pub(crate) last_seat_world_pos: Vec3,
    pub(crate) has_show_arms_before_seat: u8,
    pub(crate) show_arms_before_seat: u8,
    _pad1: [u8; 2],
    pub(crate) drive_position: Vec3,
    pub(crate) drive_rotation: Rotation,
    pub(crate) drive_wish: Vec3,
    pub(crate) drive_velocity: Vec3,
    pub(crate) drive_angles: Angles,
    pub(crate) drive_local_center: Vec3,
    pub(crate) drive_center: Vec3,
    pub(crate) drive_rotation_offset: Rotation,
    pub(crate) has_drive_camera_pivot: u8,
    _pad2: [u8; 3],
    pub(crate) drive_camera_pivot: Vec3,
    _pad3: [u8; 4],
    pub(crate) has_drive_hold: u8,
    _pad4: [u8; 7],
    pub(crate) drive_hold: TimeUntil,
    pub(crate) time_since_spawned: f64,
}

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

/// Moves the player and knows where they look.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
#[bytemuck(crate = "mat::bytemuck")]
pub(crate) struct PlayerController {
    pub(crate) component: Component,
    pub(crate) pending_gestures: i32,
    /// References `SkinnedModelRenderer`.
    pub(crate) renderer: Ptr64,
    /// References `BaseCombatWeapon`.
    pub(crate) gesture_weapon: Ptr64,
    /// References `BaseCombatWeapon`.
    pub(crate) playing_gesture_weapon: Ptr64,
    /// References `List<ModelRenderer>`.
    pub(crate) body_renderers: Ptr64,
    /// References `HashSet<ModelRenderer>`.
    pub(crate) visibility_overrides: Ptr64,
    /// References `HashSet<ModelRenderer>`.
    pub(crate) visibility_overrides_next: Ptr64,
    /// References `HashSet<GameObject>`.
    pub(crate) viewer_tagged: Ptr64,
    /// References `HashSet<GameObject>`.
    pub(crate) viewer_tag_targets: Ptr64,
    /// References `List<GameObject>`.
    pub(crate) viewer_tag_removals: Ptr64,
    /// References `string`.
    pub(crate) toggle_camera_mode_button: Ptr64,
    /// References `TagSet`.
    pub(crate) camera_collision_ignore: Ptr64,
    /// References `Rigidbody`.
    pub(crate) body: Ptr64,
    /// References `CapsuleCollider`.
    pub(crate) body_collider: Ptr64,
    /// References `BoxCollider`.
    pub(crate) feet_collider: Ptr64,
    pub(crate) collider_object: Ptr64<GameObject>,
    /// References `TagSet`.
    pub(crate) body_collision_tags: Ptr64,
    pub(crate) sync: [Ptr64; 6],
    /// References `Model`.
    pub(crate) first_person_body_model: Ptr64,
    /// References `BoneCollection.Bone`.
    pub(crate) first_person_chest: Ptr64,
    /// References `BoneCollection.Bone`.
    pub(crate) first_person_neck: Ptr64,
    /// References `bool[]`.
    pub(crate) first_person_upper_body: Ptr64,
    /// References `Dictionary<ModelRenderer, FirstPersonBodyCopy>`.
    pub(crate) first_person_body_copies: Ptr64,
    /// References `Dictionary<ModelRenderer, FirstPersonBodyCopy>`.
    pub(crate) first_person_shadow_copies: Ptr64,
    /// References `HashSet<GameObject>`.
    pub(crate) first_person_hidden_attachments: Ptr64,
    /// References `List<ModelRenderer>`.
    pub(crate) first_person_stale_copies: Ptr64,
    /// References `IDisposable`.
    pub(crate) first_person_preview_hook: Ptr64,
    /// References `SceneModel`.
    pub(crate) first_person_preview_model: Ptr64,
    pub(crate) ground_object: Ptr64<GameObject>,
    /// References `Component`.
    pub(crate) ground_component: Ptr64,
    /// References `Surface`.
    pub(crate) ground_surface: Ptr64,
    /// References `PhysicsShape`.
    pub(crate) ground_shape: Ptr64,
    /// References `string`.
    pub(crate) duck_button: Ptr64,
    /// References `string`.
    pub(crate) alt_move_button: Ptr64,
    /// References `string`.
    pub(crate) use_button: Ptr64,
    /// References `MoveMode`.
    pub(crate) mode: Ptr64,
    /// References `List<MoveMode>`.
    pub(crate) move_modes: Ptr64,
    /// References `Component`.
    pub(crate) hovered: Ptr64,
    /// References `Component`.
    pub(crate) pressed: Ptr64,
    /// References `List<IPressable.Tooltip>`.
    pub(crate) tooltips: Ptr64,
    /// References `List<SceneTraceResult>`.
    pub(crate) look_hits: Ptr64,
    /// References `List<IPressable>`.
    pub(crate) pressables: Ptr64,
    pub(crate) look_hit_object: Ptr64<GameObject>,
    /// References `Component`.
    pub(crate) look_found: Ptr64,
    /// References `List<SceneTraceResult>`.
    pub(crate) lift_hits: Ptr64,
    /// References `List<SceneTraceResult>`.
    pub(crate) exit_hits: Ptr64,
    /// References `List<SceneTraceResult>`.
    pub(crate) ground_hits: Ptr64,
    /// References `List<SceneTraceResult>`.
    pub(crate) probe_hits: Ptr64,
    /// References `List<SceneTraceResult>`.
    pub(crate) feet_hits: Ptr64,
    /// References `List<SceneTraceResult>`.
    pub(crate) upper_hits: Ptr64,
    /// References `List<SceneTraceResult>`.
    pub(crate) approach_hits: Ptr64,
    pub(crate) rotation_angle_limit: f32,
    pub(crate) rotation_speed: f32,
    pub(crate) footstep_volume: f32,
    pub(crate) aim_strength_eyes: f32,
    pub(crate) aim_strength_head: f32,
    pub(crate) aim_strength_body: f32,
    pub(crate) eye_distance_from_top: f32,
    pub(crate) camera_distance: f32,
    pub(crate) viewer_camera_distance: f32,
    pub(crate) eyez: f32,
    pub(crate) last_camera_duck_fraction: f32,
    pub(crate) body_radius: f32,
    pub(crate) body_height: f32,
    pub(crate) body_mass: f32,
    pub(crate) brake_power: f32,
    pub(crate) air_friction: f32,
    pub(crate) headroom: f32,
    pub(crate) fall_distance: f32,
    pub(crate) ground_hash: i32,
    pub(crate) first_person_preview_delta: f32,
    pub(crate) first_person_preview_hook_time: f32,
    pub(crate) ground_friction: f32,
    pub(crate) walk_speed: f32,
    pub(crate) run_speed: f32,
    pub(crate) ducked_speed: f32,
    pub(crate) jump_speed: f32,
    pub(crate) ducked_height: f32,
    pub(crate) duck_duration: f32,
    pub(crate) unduck_duration: f32,
    pub(crate) acceleration_time: f32,
    pub(crate) deacceleration_time: f32,
    pub(crate) jump_boost: f32,
    pub(crate) coyote_time: f32,
    pub(crate) reach_length: f32,
    pub(crate) pitch_clamp: f32,
    pub(crate) look_sensitivity: f32,
    pub(crate) duck_input_elapsed: f32,
    pub(crate) jump_animation_pending: u8,
    pub(crate) use_animator_controls: u8,
    pub(crate) grounded_slide_skid: u8,
    pub(crate) enable_footstep_sounds: u8,
    pub(crate) use_camera_controls: u8,
    pub(crate) third_person: u8,
    pub(crate) hide_body_in_first_person: u8,
    pub(crate) show_arms_in_first_person: u8,
    pub(crate) use_first_person_animation: u8,
    pub(crate) cast_shadows_in_first_person: u8,
    pub(crate) use_fov_from_preferences: u8,
    pub(crate) show_rigid_body_component: u8,
    pub(crate) show_collider_component: u8,
    pub(crate) is_climbing: u8,
    pub(crate) is_swimming: u8,
    pub(crate) is_ducking: u8,
    pub(crate) was_using_look_controls: u8,
    pub(crate) was_falling: u8,
    pub(crate) first_person_show_arms: u8,
    pub(crate) first_person_preview_hook_passed: u8,
    pub(crate) debug_footsteps: u8,
    pub(crate) ground_is_dynamic: u8,
    pub(crate) can_coyote_jump: u8,
    pub(crate) use_input_controls: u8,
    pub(crate) enable_jump_boost: u8,
    pub(crate) run_by_default: u8,
    pub(crate) hold_to_jump: u8,
    pub(crate) enable_pressing: u8,
    pub(crate) use_look_controls: u8,
    pub(crate) rotate_with_ground: u8,
    pub(crate) duck_input: u8,
    pub(crate) is_duck_transition: u8,
    pub(crate) step_debug: u8,
    pub(crate) step_grounded: u8,
    _pad1: [u8; 2],
    /// References `string`.
    pub(crate) footstep_mixer_name: Ptr64,
    pub(crate) footstep_mixer_id: Guid,
    pub(crate) has_ducked_eye_distance_from_top: u8,
    _pad2: [u8; 3],
    pub(crate) ducked_eye_distance_from_top: f32,
    pub(crate) camera_offset: Vec3,
    pub(crate) wish_velocity: Vec3,
    pub(crate) velocity: Vec3,
    pub(crate) ground_velocity: Vec3,
    pub(crate) ground_transform: Transform,
    pub(crate) eye_angles: Angles,
    pub(crate) eye_transform: Transform,
    pub(crate) prev_position: Vec3,
    pub(crate) fall_velocity: Vec3,
    pub(crate) local_ground_transform: Transform,
    _pad3: [u8; 4],
    pub(crate) first_person_preview_batch: Ptr64,
    pub(crate) first_person_preview_ticket: i64,
    pub(crate) first_person_preview_transform: Transform,
    pub(crate) ground_normal: Vec3,
    _pad4: [u8; 4],
    pub(crate) time_until_allowed_ground: TimeUntil,
    pub(crate) time_since_grounded: f64,
    pub(crate) time_since_ungrounded: f64,
    pub(crate) body_duck_offset: Vec3,
    _pad5: [u8; 4],
}

impl Mirror for Player {
    const FIELDS: &[(&str, usize)] = &[
        ("GameObject", offset_of!(Self, component.game_object)),
        ("_id._a", offset_of!(Self, component.id)),
        (
            "SeatedCameraDistance",
            offset_of!(Self, seated_camera_distance),
        ),
        ("_cachedSeat", offset_of!(Self, cached_seat)),
        ("PhysgunColor", offset_of!(Self, physgun_color)),
        ("Controller", offset_of!(Self, controller)),
        ("PlayerData", offset_of!(Self, player_data)),
        ("_viewModelDropTime", offset_of!(Self, view_model_drop_time)),
        ("Health", offset_of!(Self, health)),
        ("MaxArmour", offset_of!(Self, max_armour)),
        ("IsNoclipping", offset_of!(Self, is_noclipping)),
        ("DrivePosition._vec.X", offset_of!(Self, drive_position)),
        ("_driveHold", offset_of!(Self, has_drive_hold)),
        (
            "_timeSinceSpawned.time",
            offset_of!(Self, time_since_spawned),
        ),
    ];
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

impl Mirror for PlayerController {
    const FIELDS: &[(&str, usize)] = &[
        ("GameObject", offset_of!(Self, component.game_object)),
        ("_pendingGestures", offset_of!(Self, pending_gestures)),
        ("_renderer", offset_of!(Self, renderer)),
        ("Body", offset_of!(Self, body)),
        ("GroundObject", offset_of!(Self, ground_object)),
        ("Mode", offset_of!(Self, mode)),
        ("BodyHeight", offset_of!(Self, body_height)),
        ("WalkSpeed", offset_of!(Self, walk_speed)),
        ("ThirdPerson", offset_of!(Self, third_person)),
        ("IsDucking", offset_of!(Self, is_ducking)),
        ("Velocity._vec.X", offset_of!(Self, velocity)),
        ("EyeAngles.pitch", offset_of!(Self, eye_angles)),
        (
            "EyeTransform.Position._vec.X",
            offset_of!(Self, eye_transform),
        ),
        ("GroundNormal._vec.X", offset_of!(Self, ground_normal)),
        ("bodyDuckOffset._vec.X", offset_of!(Self, body_duck_offset)),
    ];
}

#[cfg(test)]
mod tests {
    use mat::{Addr, Expr, Map, Memory, Process};

    use super::*;
    use crate::types::mirror::check;

    /// Finds the game and the player in it.
    fn game() -> (Process, Map, Addr) {
        let sbox = Process::find("sbox").unwrap();
        let local: Expr = "[package.facepunch.sandbox!Player.LocalPlayer]"
            .parse()
            .unwrap();
        // Old copies of the gamemode have no player, and each map picks a copy at random.
        let (map, at) = (0..50)
            .find_map(|_| {
                let map = sbox.map().unwrap();
                let at = local.resolve(&sbox, &map).ok()?.at;
                (at != Addr::default()).then_some((map, at))
            })
            .expect("the player should have spawned");
        (sbox, map, at)
    }

    #[test]
    #[ignore = "needs s&box running with a player in the sandbox gamemode"]
    fn structs_match_the_running_game() {
        let (sbox, map, at) = game();
        check::<Player>(&sbox, &map, at).unwrap();
        let player: Player = sbox.read(at).unwrap();
        assert!((0.0..=player.max_health).contains(&player.health));

        let at = player.component.game_object;
        check::<GameObject>(&sbox, &map, at.into()).unwrap();
        let object: GameObject = sbox.read(at).unwrap();
        assert!(!object.parent.is_null());

        check::<GameTransform>(&sbox, &map, object.game_transform.into()).unwrap();
        let transform: GameTransform = sbox.read(object.game_transform).unwrap();
        assert_eq!(transform.game_object, at);

        check::<PlayerController>(&sbox, &map, player.controller.into()).unwrap();
        let controller: PlayerController = sbox.read(player.controller).unwrap();
        let owner = controller.component.game_object;
        assert_eq!(owner, at);
    }
}
