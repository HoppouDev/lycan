//! Lets `bevy_hanabi` simulate what the game shows as particles.

pub(in crate::map) mod follow;
mod modifiers;
mod points;

use bevy::camera::visibility::{NoFrustumCulling, RenderLayers};
use bevy::prelude::*;
use bevy_hanabi::prelude::*;
use lycan_map::Sprite;

use self::modifiers::{Fly, Forget, FromPoint, Look};
use super::MAP_LAYER;
use super::characters::Cast;
use super::haze::HAZE;

/// Is the name of the property that says which particles are still valid.
const GENERATION: &str = "generation";

/// Is a sort of particles, which all look alike and share one effect.
#[derive(Clone, Component, Copy, Debug, Eq, PartialEq)]
pub(in crate::map) enum Sort {
    /// Flies up where something hits the water.
    Spray,
    /// Grows on the water.
    Ring,
    /// Is below the water.
    Bubble,
    /// Flies through the air.
    Drop,
    /// Shines on a fish.
    Sparkle,
    /// Is a ball of dust.
    Ball,
}

impl Sort {
    const ALL: [Sort; 6] = [
        Sort::Spray,
        Sort::Ring,
        Sort::Bubble,
        Sort::Drop,
        Sort::Sparkle,
        Sort::Ball,
    ];

    /// Returns how many of them can be there at once.
    ///
    /// This is more than twice of what ten people need, because old ones still take up places right after a jump.
    fn most(self) -> u32 {
        match self {
            Sort::Ring | Sort::Sparkle => 512,
            Sort::Drop => 1024,
            Sort::Spray => 2048,
            Sort::Bubble | Sort::Ball => 4096,
        }
    }

    /// Returns its picture, which a ball has none of.
    fn sprite(self) -> Option<Sprite> {
        Some(match self {
            Sort::Spray => Sprite::Splash,
            Sort::Ring => Sprite::Ripple,
            Sort::Bubble => Sprite::Bubble,
            Sort::Drop => Sprite::Drop,
            Sort::Sparkle => Sprite::Sparkle,
            Sort::Ball => return None,
        })
    }

    /// Returns whether the light of the map falls on it, which the game leaves out for some.
    fn is_lit(self) -> bool {
        !matches!(self, Sort::Drop | Sort::Sparkle)
    }

    /// Returns the function in `looks.wesl` that shows it.
    fn function(self) -> &'static str {
        match self {
            Sort::Spray => "spray",
            Sort::Ring => "ring",
            Sort::Bubble => "bubble",
            Sort::Drop => "drop",
            Sort::Sparkle => "sparkle",
            Sort::Ball => "ball",
        }
    }

    /// Returns what simulates and shows all particles of this sort.
    fn effect(self) -> EffectAsset {
        let mut module = Module::default();
        module.add_property(GENERATION, 0_u32.into());
        module.add_texture_slot("haze", SlotDimension::D3);
        if self.sprite().is_some() {
            module.add_texture_slot("picture", SlotDimension::D2);
        }
        EffectAsset::new(self.most(), SpawnerSettings::default(), module)
            .with_name(self.function())
            .with_motion_integration(MotionIntegration::None)
            .init(FromPoint)
            .update(Fly)
            .update(Forget)
            .render(Look(self))
    }
}

/// Creates the effects of all sorts again when there are other characters, who bring the pictures.
pub(in crate::map) fn create(
    mut commands: Commands,
    cast: Res<Cast>,
    mut seen: Local<u32>,
    mut effects: ResMut<Assets<EffectAsset>>,
    old: Query<Entity, With<Sort>>,
) {
    if std::mem::replace(&mut *seen, cast.version()) == cast.version() {
        return;
    }
    for entity in &old {
        commands.entity(entity).despawn();
    }
    if !cast.is_ready() {
        return;
    }
    for sort in Sort::ALL {
        let picture = sort.sprite().map(|sprite| cast.sprite(sprite));
        // Those without their picture would be white.
        if picture == Some(None) {
            continue;
        }
        let pictures = [Some(HAZE), picture.flatten()];
        commands.spawn((
            sort,
            ParticleEffect::new(effects.add(sort.effect())),
            EffectMaterial {
                images: pictures.into_iter().flatten().collect(),
            },
            EffectProperties::default(),
            SpawnPoints::default(),
            Visibility::Hidden,
            NoFrustumCulling,
            RenderLayers::layer(MAP_LAYER),
        ));
    }
}
