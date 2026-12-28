//! Mirrors what every component starts with.

use mat::Ptr64;
use mat::bytemuck::{Pod, Zeroable};

use super::game_object::GameObject;
use super::guid::Guid;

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
