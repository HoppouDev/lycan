//! Mirrors the ids that objects, components and connections have.

use mat::bytemuck::{Pod, Zeroable};

/// Identifies an object or component.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Pod, Zeroable)]
#[bytemuck(crate = "mat::bytemuck")]
pub(crate) struct Guid(pub(crate) [u8; 16]);
