//! Says how a camera sees the voxels.

use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::extract_component::ExtractComponent;
use bevy::render::render_resource::ShaderType;

/// Is how voxels look.
#[derive(Clone, Component, Copy, Debug, Default, Eq, ExtractComponent, PartialEq, Reflect)]
#[extract_app(RenderApp)]
pub enum Look {
    /// Shows a solid shape with light and shadow.
    #[default]
    Surface,
    /// Shows a glow that can be seen through.
    Fog,
    /// Shows how much time each column has in all, for a view from above without perspective.
    Flat,
}

impl Look {
    /// Returns how many frames are averaged, after which more make no visible difference.
    pub fn frames(self) -> u32 {
        match self {
            // Light comes from many directions, and each frame only follows two of them.
            Look::Surface => 64,
            Look::Fog | Look::Flat => 16,
        }
    }
}

/// Says how a camera sees the voxels, with the same fields as in the shader.
#[derive(Clone, Component, Copy, Debug, Default, ExtractComponent, PartialEq, ShaderType)]
#[extract_app(RenderApp)]
pub struct Rays {
    /// Is the lowest corner of the volume in meters.
    pub low: Vec3,
    /// Is the side of a voxel in meters.
    pub voxel: f32,
    /// Is how many blocks the volume has on each axis.
    pub blocks: UVec3,
    /// Is the level where the surface is, and where the fog starts.
    pub least: f32,
    /// Is how many bricks the textures have on each axis.
    pub bricks: UVec3,
    /// Is the level that gets the first color.
    pub cold: f32,
    /// Points to the sun.
    pub sun: Vec3,
    /// Is the level that gets the last color.
    pub hot: f32,
    /// Is how much light a meter of the hottest fog holds back.
    pub fog: f32,
    /// Counts the frames of the same picture, which only the render world knows.
    pub frame: u32,
    /// Is how far beside the middle of a pixel this frame looks, which only the render world knows.
    pub aside: Vec2,
    /// Is the length of a step through fog in voxels.
    pub step: f32,
    /// Is the time for a cubic meter at the level 0, and how often it doubles until the level 1.
    pub scale: Vec2,
    /// Is how far the fog goes on in the ground in meters, because time is counted at the feet.
    pub deep: f32,
    /// Is the exposure, the brightness and the saturation of the map.
    pub film: Vec3,
    /// Is how much this frame counts in the picture of the map, which only the render world knows.
    pub share: f32,
    /// Is how much of their own colors marked pixels of the map keep, and the exposure of those.
    pub own: Vec2,
    /// Is where haze starts and ends in inches and its falloff, which only the render world knows.
    pub haze: Vec3,
}
