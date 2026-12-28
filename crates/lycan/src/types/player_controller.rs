//! Mirrors what moves a player in every gamemode.
//!
//! A `sync` field holds the delegates that the compiler adds for `[Sync]` properties, two for each.

use std::mem::offset_of;

use glam::Vec3;
use mat::Ptr64;
use mat::bytemuck::{Pod, Zeroable};

use super::component::Component;
use super::game_object::GameObject;
use super::guid::Guid;
use super::mirror::Mirror;
use super::time_until::TimeUntil;
use super::transform::{Angles, Transform};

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
