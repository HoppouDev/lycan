//! Lets rain fall on the map, with splashes and rings where it ends.

use std::fmt::Write;

use bevy::camera::visibility::{NoFrustumCulling, RenderLayers};
use bevy::prelude::*;
use bevy_hanabi::AlphaMode;
use bevy_hanabi::prelude::*;
use bevy_hanabi::{CompiledParticleEffect, EffectSpawner};
use lycan_recording::METERS;

use super::modifiers::{Look, Move};
use crate::map::camera::MapView;
use crate::map::haze::HAZE;
use crate::map::heights::Heights;
use crate::map::land::Land;
use crate::map::sprites::squares;
use crate::map::{CurrentWeather, MAP_LAYER};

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

/// Are the names of the properties that change in each frame.
const EYE: &str = "eye";
const TIME: &str = "time";
const AMOUNT: &str = "amount";

/// Are where a drop ends, where it drips from, its times with whether it is on water and drips, its number and its seed.
const ATTRIBUTES: &[Attribute] = &[
    Attribute::POSITION,
    Attribute::F32X3_0,
    Attribute::F32X4_0,
    Attribute::U32_0,
    Attribute::U32_1,
];

const IMPORTS: &str =
    "import lycan_render::map::particles::rain::{Drop, Look, Weather, drawn, find, rain_color};
import lycan_render::map::particles::looks::in_air;
";
/// Gives each drop its number, and its place if it drips.
const BEGIN: &str = "
    let slot = location.update_index;
    var drips = DRIPS;
    particle.u32_0 = slot;
    particle.f32x3_0 = drips[(max(slot, DROPS) - DROPS) / DROPS_OF_DRIP];
    particle.f32x4_0 = vec4<f32>(0.0, -1.0, 0.0, 0.0);
";
/// Finds where each drop is now.
const FALL: &str = "
    let now = properties[properties_array_index];
    let weather = Weather(now.eye, now.time, now.amount);
    let drop = find(particle.u32_0, particle.f32x3_0, weather, LOOK, material_texture_1);
    particle.position = drop.end;
    particle.f32x4_0 = vec4<f32>(drop.time, drop.hit, f32(drop.is_on_water), f32(drop.is_drip));
    particle.u32_1 = drop.seed;
";
/// Shows a part of a drop, whose number is the height of its square.
const VERTEX: &str = "
    let drop = Drop(position, f32x4_0.x, f32x4_0.y, f32x4_0.z > 0.5, f32x4_0.w > 0.5, u32_1);
    let part = u32(vertex_position.z + 0.5);
    let drawn = drawn(drop, part, uv, LOOK);
    position = drawn.place;
    axis_x = drawn.right;
    axis_y = drawn.up;
    size = vec3<f32>(1.0, 1.0, 0.0);
    color = vec4<f32>(f32(part), 0.0, 0.0, drawn.alpha);
    out.uv = drawn.uv;
";
/// Shows its picture.
const FRAGMENT: &str = "
    color = rain_color(
        u32(color.r + 0.5), uv, color.a, in.position,
        material_texture_2, material_texture_3, material_texture_4, material_sampler_2);
    color = in_air(color, in.position, material_texture_0, material_sampler_0);
";

/// Is all rain on a map.
#[derive(Component, Debug)]
pub(in crate::map) struct Rain {
    /// Is how many drops there are.
    count: u32,
    /// Is whether the graphics card has all drops, which then fall again and again.
    is_full: bool,
}

/// Returns the rain for a map that can have some.
pub(in crate::map) fn rain(
    rain: &lycan_map::Rain,
    heights: &Heights,
    pictures: &[Handle<Image>],
    images: &mut Assets<Image>,
    meshes: &mut Assets<Mesh>,
    effects: &mut Assets<EffectAsset>,
    root: Entity,
) -> impl Bundle {
    let count = DROPS + rain.drips.len().min(DRIPS) as u32 * DROPS_OF_DRIP;
    // Parts without a picture are clear.
    let clear = images.add(Image::transparent());
    let picture = |number: Option<usize>| number.map_or(clear.clone(), |one| pictures[one].clone());
    let images = vec![
        HAZE,
        // Shortcut: needs a card that can filter such numbers, give hanabi slots without a filter if one cannot.
        images.add(heights.picture()),
        picture(Some(rain.drop)),
        picture(rain.splash),
        picture(rain.ripple),
    ];
    let corners = [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
    let uvs: Vec<_> = (0..PARTS).flat_map(|_| corners).collect();
    // Hanabi only takes meshes with normals, even if nothing needs them.
    let normals = vec![[0.0, 0.0, 1.0]; uvs.len()];
    let parts = squares(PARTS)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    (
        Rain {
            count,
            is_full: false,
        },
        ParticleEffect::new(effects.add(effect(count, &constants(rain, heights)))),
        EffectMesh(meshes.add(parts)),
        EffectMaterial { images },
        EffectProperties::default(),
        Visibility::Hidden,
        ChildOf(root),
        NoFrustumCulling,
        RenderLayers::layer(MAP_LAYER),
    )
}

/// Returns what moves and shows this many drops.
fn effect(count: u32, constants: &str) -> EffectAsset {
    let mut module = Module::default();
    module.add_property(EYE, Vec3::ZERO.into());
    module.add_property(TIME, 0.0.into());
    module.add_property(AMOUNT, 0.0.into());
    module.add_texture_slot("haze", SlotDimension::D3);
    for name in ["heights", "drop", "splash", "ring"] {
        module.add_texture_slot(name, SlotDimension::D2);
    }
    let fall = Move {
        context: ModifierContext::Update,
        attributes: ATTRIBUTES,
        imports: IMPORTS.to_owned(),
        outside: constants.to_owned(),
        code: FALL.to_owned(),
    };
    let begin = Move {
        context: ModifierContext::Init,
        code: BEGIN.to_owned(),
        ..fall.clone()
    };
    let look = Look {
        attributes: ATTRIBUTES,
        imports: IMPORTS.to_owned(),
        outside: constants.to_owned(),
        vertex: VERTEX.to_owned(),
        fragment: FRAGMENT.to_owned(),
        is_round: false,
    };
    EffectAsset::new(count, SpawnerSettings::default(), module)
        .with_name("rain")
        .with_alpha_mode(AlphaMode::Blend)
        .with_motion_integration(MotionIntegration::None)
        .init(begin)
        .update(fall)
        .render(look)
}

/// Returns everything about a map that never changes, as code.
fn constants(rain: &lycan_map::Rain, heights: &Heights) -> String {
    let three = |place: Vec3| format!("vec3<f32>({:?}, {:?}, {:?})", place.x, place.y, place.z);
    let mut code = format!(
        "
const DROPS: u32 = {DROPS}u;
const DROPS_OF_DRIP: u32 = {DROPS_OF_DRIP}u;
const LOOK: Look = Look(vec2<f32>({:?}, {:?}), {:?}, {:?}, {}, {});
const DRIPS = array<vec3<f32>, {DRIPS}>(",
        heights.middle.x,
        heights.middle.y,
        heights.side,
        widest().min(heights.side),
        // Shaders may not know infinity, which is how far down maps go.
        three(heights.low.max(Vec3::splat(-1e9))),
        three(heights.high.min(Vec3::splat(1e9))),
    );
    for slot in 0..DRIPS {
        let drip = rain.drips.get(slot).copied().unwrap_or_default();
        let _ = write!(code, "{}, ", three(drip));
    }
    code + ");\n"
}

/// Returns the largest side of a square that still has enough drops in the heaviest rain.
fn widest() -> f32 {
    (DROPS as f32 / (HEAVIEST * LOOP)).sqrt() * NEAR
}

/// Lets it rain as much as the weather says.
pub(in crate::map) fn follow(
    land: Res<Land>,
    weather: Res<CurrentWeather>,
    time: Res<Time<Virtual>>,
    views: Query<&GlobalTransform, With<MapView>>,
    mut rains: Query<(&mut EffectProperties, &mut Visibility), With<Rain>>,
) {
    let Some(known) = land.weather() else { return };
    let amount = known.air(&weather.0).rain.min(HEAVIEST);
    let eye = views
        .iter()
        .next()
        .map_or(Vec3::ZERO, |view| view.translation());
    for (mut properties, mut visibility) in &mut rains {
        visibility.set_if_neq(match amount > 0.0 {
            true => Visibility::Inherited,
            false => Visibility::Hidden,
        });
        if amount > 0.0 {
            properties.set(EYE, (vec3(eye.x, -eye.z, eye.y) / METERS).into());
            properties.set(TIME, time.elapsed_secs_wrapped().into());
            properties.set(AMOUNT, amount.into());
        }
    }
}

/// Creates all drops at once as soon as the graphics card can show them.
pub(in crate::map) fn fill(
    mut rains: Query<(
        &mut Rain,
        &mut EffectSpawner,
        &CompiledParticleEffect,
        &InheritedVisibility,
    )>,
) {
    for (mut rain, mut spawner, compiled, visibility) in &mut rains {
        let can_begin = !rain.is_full && compiled.is_ready() && visibility.get();
        spawner.spawn_count = if can_begin { rain.count } else { 0 };
        rain.is_full |= can_begin;
    }
}
