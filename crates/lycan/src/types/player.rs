//! Mirrors the player of the sandbox gamemode.
//!
//! A `sync` field holds the delegates that the compiler adds for `[Sync]` properties, two for each.

use std::mem::offset_of;

use glam::Vec3;
use mat::Ptr64;
use mat::bytemuck::{Pod, Zeroable};

use super::component::Component;
use super::game_object::GameObject;
use super::mirror::Mirror;
use super::player_controller::PlayerController;
use super::time_until::TimeUntil;
use super::transform::{Angles, Rotation};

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
