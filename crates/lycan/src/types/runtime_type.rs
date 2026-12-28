//! Mirrors the `Type` of .NET.

use std::mem::offset_of;

use mat::Ptr64;
use mat::bytemuck::{Pod, Zeroable};

use super::mirror::Mirror;

/// Is the `Type` of a class.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
#[bytemuck(crate = "mat::bytemuck")]
pub(crate) struct RuntimeType {
    pub(crate) class: Ptr64,
    pub(crate) keepalive: Ptr64,
    pub(crate) cache: u64,
    /// Points to what every object of the class starts with.
    pub(crate) handle: Ptr64,
}

impl Mirror for RuntimeType {
    const FIELDS: &[(&str, usize)] = &[("m_handle", offset_of!(Self, handle))];
}
