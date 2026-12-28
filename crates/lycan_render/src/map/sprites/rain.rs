//! Lets rain fall on the map, with splashes and rings where it ends.

use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, BlendComponent, BlendFactor, BlendState, RenderPipelineDescriptor, ShaderType,
    SpecializedMeshPipelineError,
};
use bevy::shader::ShaderRef;

use super::{COVERING, sprites, squares};
use crate::map::CurrentWeather;
use crate::map::haze::HAZE;
use crate::map::heights::Heights;
use crate::map::land::Land;

/// Is how many drops there can be at once.
const DROPS: u32 = 24_000;
/// Is how many places can drip, and how many drops each of them has.
const DRIPS: usize = 32;
const DROPS_OF_DRIP: u32 = 40;
/// Is how many squares each drop has: for itself, its splash and its ring.
const PARTS: u32 = 3;
/// Is after how many seconds a drop falls again.
const LOOP: f32 = 2.0;
/// Is the side of the square around a camera that is as large as the circle in the game.
const NEAR: f32 = 5317.0;
/// Is the most drops in a second around a player, with which places drip the fastest.
const HEAVIEST: f32 = 600.0;

/// Hides what is behind, and tells in the alpha of the picture how much of a pixel moves fast.
const FAST: BlendState = BlendState {
    alpha: BlendComponent {
        dst_factor: BlendFactor::OneMinusSrcAlpha,
        ..COVERING.alpha
    },
    ..COVERING
};

/// Is the material that shows all drops.
#[derive(Asset, AsBindGroup, Clone, Debug, TypePath)]
pub(crate) struct Fall {
    #[uniform(0)]
    look: Look,
    #[texture(1)]
    #[sampler(2)]
    drop: Handle<Image>,
    #[texture(3)]
    splash: Handle<Image>,
    #[texture(4)]
    ripple: Handle<Image>,
    #[texture(5, sample_type = "float", filterable = false, visibility(vertex))]
    heights: Handle<Image>,
    #[texture(6, dimension = "3d")]
    #[sampler(7)]
    haze: Handle<Image>,
}

/// Has the same fields as in the shader, all in inches with z up.
#[derive(Clone, Copy, Debug, PartialEq, ShaderType)]
struct Look {
    /// Is the square that has heights.
    middle: Vec2,
    side: f32,
    /// Is the side of the square where it rains when the camera is outside of the map.
    wide: f32,
    /// Is where one can walk.
    low: Vec3,
    /// Is how many drops fall in a second around a camera there.
    amount: f32,
    high: Vec3,
    has_splash: u32,
    has_ripple: u32,
    drips: [Vec4; DRIPS],
}

/// Returns the rain for a map that can have some.
pub(in crate::map) fn rain(
    rain: &lycan_map::Rain,
    heights: &Heights,
    pictures: &[Handle<Image>],
    images: &mut Assets<Image>,
    meshes: &mut Assets<Mesh>,
    falls: &mut Assets<Fall>,
    root: Entity,
) -> impl Bundle {
    let mut drips = [Vec4::ZERO; DRIPS];
    for (slot, drip) in drips.iter_mut().zip(&rain.drips) {
        *slot = drip.extend(0.0);
    }
    let count = DROPS + rain.drips.len().min(DRIPS) as u32 * DROPS_OF_DRIP;
    let picture = |number: Option<usize>| pictures[number.unwrap_or(rain.drop)].clone();
    let fall = Fall {
        look: Look {
            middle: heights.middle,
            side: heights.side,
            wide: widest().min(heights.side),
            // Shaders may not know infinity, which is how far down maps go.
            low: heights.low.max(Vec3::splat(-1e9)),
            amount: 0.0,
            high: heights.high,
            has_splash: u32::from(rain.splash.is_some()),
            has_ripple: u32::from(rain.ripple.is_some()),
            drips,
        },
        drop: picture(None),
        splash: picture(rain.splash),
        ripple: picture(rain.ripple),
        heights: images.add(heights.picture()),
        haze: HAZE,
    };
    (
        Mesh3d(meshes.add(squares(count * PARTS))),
        MeshMaterial3d(falls.add(fall)),
        Visibility::Hidden,
        sprites(root),
    )
}

/// Returns the largest side of a square that still has enough drops in the heaviest rain.
fn widest() -> f32 {
    (DROPS as f32 / (HEAVIEST * LOOP)).sqrt() * NEAR
}

/// Lets it rain as much as the weather says.
pub(in crate::map) fn follow(
    land: Res<Land>,
    weather: Res<CurrentWeather>,
    mut falls: ResMut<Assets<Fall>>,
    mut rains: Query<(&MeshMaterial3d<Fall>, &mut Visibility)>,
) {
    let Some(known) = land.weather() else { return };
    let amount = known.air(&weather.0).rain.min(HEAVIEST);
    for (fall, mut visibility) in &mut rains {
        visibility.set_if_neq(match amount > 0.0 {
            true => Visibility::Inherited,
            false => Visibility::Hidden,
        });
        // Each access tells Bevy to prepare the material again.
        if falls
            .get(fall)
            .is_some_and(|fall| fall.look.amount != amount)
            && let Some(mut fall) = falls.get_mut(fall)
        {
            fall.look.amount = amount;
        }
    }
}

impl Material for Fall {
    fn vertex_shader() -> ShaderRef {
        "embedded://lycan_render/map/sprites/rain.wesl".into()
    }

    fn fragment_shader() -> ShaderRef {
        "embedded://lycan_render/map/sprites/rain.wesl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }

    fn specialize(
        _: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &MeshVertexBufferLayoutRef,
        _: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        let targets = descriptor.fragment.iter_mut();
        for target in targets.flat_map(|fragment| fragment.targets.iter_mut().flatten()) {
            target.blend = Some(FAST);
        }
        Ok(())
    }
}
