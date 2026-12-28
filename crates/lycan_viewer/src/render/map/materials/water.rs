//! Has the material for the water of a map, whose shader is a port of that of the game.

use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError,
};
use bevy::shader::ShaderRef;

use crate::camera::View;
use crate::picture::Painter;
use crate::render::Rest;

/// Is the water of a map.
#[derive(Asset, AsBindGroup, Clone, Debug, TypePath)]
pub(crate) struct Water {
    #[uniform(0)]
    look: Look,
    #[sampler(1)]
    #[texture(2)]
    waves_0: Handle<Image>,
    #[texture(3)]
    waves_1: Handle<Image>,
    #[texture(4)]
    foam: Handle<Image>,
    /// Is any other texture for water without a flow.
    #[texture(5)]
    flow: Handle<Image>,
}

/// Has the values of [`lycan_map::Flow`] in the form that shaders need.
#[derive(Clone, Copy, Debug, ShaderType)]
struct Look {
    shallow: Vec3,
    start: f32,
    deep: Vec3,
    depth: f32,
    murk: Vec3,
    murk_depth: f32,
    foam_color: Vec3,
    foam_depth: f32,
    scroll: Vec4,
    waves_tiling: Vec2,
    flow_cycles: Vec2,
    waves_strength: f32,
    flow_tiling: f32,
    flow_strength: f32,
    flow_speed: f32,
    flow_power: f32,
    roughness: f32,
    metallic: f32,
    bend: f32,
    clearness: f32,
    glow: f32,
    sparkle_least: f32,
    sparkle_strength: f32,
    murk_width: f32,
    murk_strength: f32,
    foam_power: f32,
    foam_up: f32,
    foam_tiling: f32,
    foam_flow: f32,
    foam_strength: f32,
    has_flow: u32,
}

impl Water {
    /// Creates the material with the textures of the map.
    pub(crate) fn new(water: &lycan_map::Water, textures: &[Handle<Image>]) -> Self {
        let look = water.look;
        let [[x, y], [z, w]] = look.scroll;
        let texture = |number: usize| textures[number].clone();
        Water {
            look: Look {
                shallow: look.shallow.into(),
                start: look.start,
                deep: look.deep.into(),
                depth: look.depth,
                murk: look.murk.into(),
                murk_depth: look.murk_depth,
                foam_color: look.foam_color.into(),
                foam_depth: look.foam_depth,
                scroll: vec4(x, y, z, w),
                waves_tiling: look.waves_tiling.into(),
                flow_cycles: look.flow_cycles.into(),
                waves_strength: look.waves_strength,
                flow_tiling: look.flow_tiling,
                flow_strength: look.flow_strength,
                flow_speed: look.flow_speed,
                flow_power: look.flow_power,
                roughness: look.roughness,
                metallic: look.metallic,
                bend: look.bend,
                clearness: look.clearness,
                glow: look.glow,
                sparkle_least: look.sparkle_least,
                sparkle_strength: look.sparkle_strength,
                murk_width: look.murk_width,
                murk_strength: look.murk_strength,
                foam_power: look.foam_power,
                foam_up: look.foam_angle.to_radians().cos(),
                foam_tiling: look.foam_tiling,
                foam_flow: look.foam_flow,
                foam_strength: look.foam_strength,
                has_flow: u32::from(water.flow.is_some()),
            },
            waves_0: texture(water.waves[0]),
            waves_1: texture(water.waves[1]),
            foam: texture(water.foam),
            flow: texture(water.flow.unwrap_or(water.foam)),
        }
    }
}

impl Material for Water {
    fn fragment_shader() -> ShaderRef {
        "embedded://lycan_viewer/render/map/materials/water.wesl".into()
    }

    /// Lets Bevy draw everything else first, because the shader bends the picture of it.
    fn reads_view_transmission_texture(&self) -> bool {
        true
    }

    fn specialize(
        _: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &MeshVertexBufferLayoutRef,
        _: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        // Whoever is under water sees its surface too.
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

/// Lets water flow and wind blow while the window has the focus.
///
/// Both follow the clock that Bevy sends to all shaders, because changing materials would make
/// Bevy prepare all of their copies again.
/// Nothing may move while a picture is painted, because it is an average of many frames.
pub(crate) fn flow(
    mut time: ResMut<Time<Virtual>>,
    view: Single<&Rest, With<View>>,
    painters: Query<(), With<Painter>>,
) {
    match view.is_live && painters.is_empty() {
        true => time.unpause(),
        false => time.pause(),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::time::Duration;

    use bevy::time::{TimePlugin, TimeUpdateStrategy};

    use super::*;

    /// Returns clear water that only lets green through, and has one texture for everything.
    pub(crate) fn green() -> lycan_map::Water {
        lycan_map::Water {
            waves: [0, 0],
            foam: 0,
            flow: None,
            look: lycan_map::Flow {
                clearness: 1.0,
                shallow: [0.0, 1.0, 0.0],
                deep: [0.0, 1.0, 0.0],
                roughness: 0.5,
                // Without a sparkle at all, the surface has no light of its own.
                sparkle_least: f32::MAX,
                ..default()
            },
        }
    }

    /// Returns how many seconds the wind blows in frames that each take this long.
    fn wind_after(is_live: bool, frames: u32, frame: Duration) -> f32 {
        let mut app = App::new();
        app.add_plugins(TimePlugin)
            .insert_resource(TimeUpdateStrategy::ManualDuration(frame))
            .add_systems(PostUpdate, flow);
        let mut rest = Rest::new(1);
        rest.is_live = is_live;
        app.world_mut().spawn((View, rest));
        // The clock only stands still after a first frame.
        app.update();
        // This is what Bevy sends to the shaders.
        let now = |app: &App| app.world().resource::<Time>().elapsed_secs_wrapped();
        let start = now(&app);
        (0..frames).for_each(|_| app.update());
        now(&app) - start
    }

    #[test]
    fn wind_is_as_fast_as_in_the_game_whatever_the_frame_rate_is() {
        // The clock of the game counts real seconds.
        for frames in [20, 60, 180] {
            let seconds = wind_after(true, frames * 3, Duration::from_secs(1) / frames);
            assert!((seconds - 3.0).abs() < 1e-3, "{seconds} s at {frames} Hz");
        }
    }

    #[test]
    fn nothing_moves_while_the_map_is_paused() {
        let seconds = wind_after(false, 60, Duration::from_millis(16));
        assert!(seconds.abs() < f32::EPSILON, "{seconds} s passed");
    }
}
