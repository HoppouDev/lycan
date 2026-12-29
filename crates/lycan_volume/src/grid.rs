//! Says where voxels are in the world.

use glam::{IVec3, UVec3, Vec3};

use crate::area::Area;
use crate::tree::SIDE;

/// Says how to divide a part of the world into voxels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grid {
    /// Is the lowest corner in meters.
    pub low: Vec3,
    /// Is the side of a voxel in meters.
    pub voxel: f32,
    /// Is how many blocks there are on each axis.
    pub blocks: UVec3,
}

impl Grid {
    /// Creates a grid that covers an area, with room for the neighbors of its bricks.
    pub(crate) fn new(area: &Area, voxel: f32) -> Self {
        let brick = voxel * SIDE as f32;
        let low = area.low.as_vec3() - brick;
        let size = area.high.as_vec3() + brick - low;
        Grid {
            low,
            voxel,
            blocks: (size / (brick * SIDE as f32)).ceil().as_uvec3(),
        }
    }

    /// Returns the side of a brick in meters.
    pub(crate) fn brick(&self) -> f32 {
        self.voxel * SIDE as f32
    }

    /// Returns the size of everything in meters.
    pub(crate) fn size(&self) -> Vec3 {
        (self.blocks * (SIDE * SIDE) as u32).as_vec3() * self.voxel
    }

    /// Returns the lowest and the highest voxel in a cube of 1 m.
    pub(crate) fn voxels(&self, cube: IVec3) -> [IVec3; 2] {
        let [low, end] = [cube, cube + 1].map(|corner| self.voxel(corner.as_vec3()));
        [low, end - 1]
    }

    /// Returns the voxel around a place in meters, counted from the lowest corner.
    #[inline]
    pub(crate) fn voxel(&self, place: Vec3) -> IVec3 {
        ((place - self.low) / self.voxel).floor().as_ivec3()
    }
}
