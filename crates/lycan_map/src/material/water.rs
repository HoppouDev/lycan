//! Reads what the shader for water needs, whose source comes with the map as `river.shader`.

use glam::{Vec2, Vec3, Vec4Swizzles};

use super::settings::Settings;
use crate::texture::Content;

/// Has the numbers of the textures of water, or their names, and how it looks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Water<T = usize> {
    /// Are the two textures with waves, whose directions add up.
    pub waves: [T; 2],
    /// Breaks up the foam.
    pub foam: T,
    /// Has the direction of the flow in red and green, or nothing if waves only move straight on.
    pub flow: Option<T>,
    /// Is how it looks and moves.
    pub look: Flow,
}

/// Says how water looks and moves. Lengths are in inches, and colors are linear.
///
/// Values of the shader that have no effect on any water of the game are left out.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Flow {
    /// Is how often each texture with waves repeats.
    pub waves_tiling: [f32; 2],
    /// Is how much waves tilt the surface.
    pub waves_strength: f32,
    /// Is how far each texture with waves moves in a second, without a flow.
    pub scroll: [[f32; 2]; 2],
    /// Is how often the texture with the flow repeats.
    pub flow_tiling: f32,
    /// Is how far waves move before they start over.
    pub flow_strength: f32,
    /// Is how fast that goes.
    pub flow_speed: f32,
    /// Is how long each texture with waves moves before it starts over.
    pub flow_cycles: [f32; 2],
    /// Is how softly waves fade before they start over.
    pub flow_power: f32,
    /// Is how rough the surface is.
    pub roughness: f32,
    /// Is how much it reflects like metal.
    pub metallic: f32,
    /// Is how much waves bend what is behind them, as a part of the view.
    pub bend: f32,
    /// Is how much of what is behind is seen, instead of only the color of the water.
    pub clearness: f32,
    /// Is how much the color of the water shines by itself, instead of being lit.
    pub glow: f32,
    /// Is how much the two waves have to differ for a sparkle.
    pub sparkle_least: f32,
    /// Is how bright sparkles are.
    pub sparkle_strength: f32,
    /// Is the color of shallow water.
    pub shallow: [f32; 3],
    /// Is the color of deep water.
    pub deep: [f32; 3],
    /// Is the depth where the color starts to change.
    pub start: f32,
    /// Is the depth where it is that of deep water.
    pub depth: f32,
    /// Is the color of water that is too deep to see the ground.
    pub murk: [f32; 3],
    /// Is the depth where half of the change to it is done.
    pub murk_depth: f32,
    /// Is how much deeper it is at the end of that change than at its start.
    pub murk_width: f32,
    /// Is how much of the ground it hides at the end.
    pub murk_strength: f32,
    /// Is the color of the foam where the water is shallow.
    pub foam_color: [f32; 3],
    /// Is the depth where it ends.
    pub foam_depth: f32,
    /// Is how fast it gets less until there.
    pub foam_power: f32,
    /// Is how far the surface may be tilted to have foam, in degrees.
    pub foam_angle: f32,
    /// Is how often the texture of the foam repeats.
    pub foam_tiling: f32,
    /// Is how far foam moves compared to waves.
    pub foam_flow: f32,
    /// Is how much foam there is.
    pub foam_strength: f32,
}

impl Water<String> {
    /// Reads the values of a material, or returns nothing if it lacks a texture.
    pub(super) fn read(settings: &Settings) -> Option<Self> {
        // The defaults are those of the shader.
        let float = |name, default| settings.float_or(name, default);
        let color = |name| settings.color(name).unwrap_or(Vec3::ONE);
        let tint = color("Tint");
        let tinted = |name| (color(name) * tint).to_array();
        let scroll = |name| {
            let scroll = settings.vector(name).map(|scroll| scroll.xy());
            scroll.unwrap_or(Vec2::new(0.3, 0.0)).to_array()
        };
        let cycle = float("g_flFlowCycle", 0.4);
        let has_flow = settings.is_on("F_FLOW_MAP");
        let flow = has_flow.then(|| settings.texture("g_tFlowMap"));
        let strength = float("g_flFakeSpecularStrength", 0.0) * 0.01;
        Some(Water {
            waves: [
                settings.texture("g_tNormalMap")?,
                settings.texture("g_tNormalMap2")?,
            ],
            foam: settings.texture("g_tFoamMap")?,
            flow: flow.flatten(),
            look: Flow {
                waves_tiling: [
                    float("g_flNormalMapTiling", 1.0),
                    float("g_flNormalMapTiling2", 1.0),
                ],
                waves_strength: float("g_flNormalStrength", 1.0),
                scroll: [scroll("ScrollSpeed"), scroll("ScrollSpeed2")],
                flow_tiling: float("g_flFlowMapTiling", 1.0),
                flow_strength: float("g_flFlowStrength", 0.25),
                flow_speed: float("g_flFlowSpeed", 1.0),
                flow_cycles: [cycle, cycle * float("g_flFlowCycleRatio", 1.618)],
                flow_power: float("g_flFlowLerpExp", 1.0),
                roughness: float("g_flRoughness", 1.0),
                metallic: float("g_flMetallic", 0.0),
                bend: float("g_flDistortStrength", 0.5) * 0.5,
                clearness: float("g_flSceneColorBlend", 1.0),
                glow: float("g_flColorEmissionBlend", 0.0),
                sparkle_least: float("g_flFakeSpecularThreshold", -1.0) * 0.1,
                sparkle_strength: strength.min(float("g_flFakeSpecularClamp", 50.0)),
                shallow: tinted("ShallowColor"),
                deep: tinted("DeepColor"),
                start: float("g_flWaterStart", 0.0),
                depth: float("g_flWaterDepth", 200.0),
                murk: color("SceneColorDepthColor").to_array(),
                murk_depth: float("g_flSceneColorDepth", 200.0),
                murk_width: float("g_flSceneColorDepthSmoothness", 100.0),
                murk_strength: float("g_flSceneColorDepthStrength", 0.0),
                foam_color: color("FoamColor").to_array(),
                foam_depth: float("g_flFoamDepth", 32.0),
                foam_power: float("g_flFoamFalloff", 2.0),
                foam_angle: float("g_flFoamNormalAngle", 60.0),
                foam_tiling: float("g_flFoamTiling", 1.0),
                foam_flow: float("g_flFoamFlowStrength", 1.0),
                foam_strength: float("g_flFoamStrength", 1.0),
            },
        })
    }
}

impl<T> Water<T> {
    /// Replaces all textures, or returns nothing if one of them has no replacement.
    pub(super) fn with<U>(
        &self,
        find: &mut impl FnMut(&T, Content) -> Option<U>,
    ) -> Option<Water<U>> {
        let mut find = |texture| find(texture, Content::Numbers);
        let [one, other] = &self.waves;
        Some(Water {
            waves: [find(one)?, find(other)?],
            foam: find(&self.foam)?,
            flow: match &self.flow {
                Some(flow) => Some(find(flow)?),
                None => None,
            },
            look: self.look,
        })
    }
}
