//! Lets `bevy_hanabi` simulate what the game shows as particles.

pub(in crate::map) mod follow;
mod modifiers;
mod points;
pub(in crate::map) mod rain;

use bevy::camera::visibility::{NoFrustumCulling, RenderLayers};
use bevy::prelude::*;
use bevy_hanabi::AlphaMode;
use bevy_hanabi::prelude::*;
use lycan_map::Sprite;

use self::modifiers::{begin, fly, look};
use super::MAP_LAYER;
use super::characters::Cast;
use super::haze::HAZE;

/// Is the name of the property that says which particles are still valid.
const GENERATION: &str = "generation";

/// Is how often each side of a ball is divided, which makes 320 triangles.
const BALL_DETAIL: u32 = 3;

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
    /// Is a piece of the top of a dandelion.
    Fluff,
    /// Is a line along the way of someone who flies away.
    Line,
    /// Flies off a burning launcher.
    Spark,
    /// Is a star of fireworks that shines.
    Star,
    /// Is a star that a rocket leaves behind, which only has a color.
    Ember,
    /// Is the light around what shines.
    Glow,
    /// Is the text over somebody with a new rank.
    Rank,
}

impl Sort {
    const ALL: [Sort; 13] = [
        Sort::Spray,
        Sort::Ring,
        Sort::Bubble,
        Sort::Drop,
        Sort::Sparkle,
        Sort::Ball,
        Sort::Fluff,
        Sort::Line,
        Sort::Spark,
        Sort::Star,
        Sort::Ember,
        Sort::Glow,
        Sort::Rank,
    ];

    /// Returns how many of them can be there at once.
    ///
    /// This is more than twice of what ten people need, because old ones still take up places right after a jump.
    fn most(self) -> u32 {
        match self {
            Sort::Ring | Sort::Sparkle | Sort::Glow | Sort::Rank => 512,
            Sort::Drop => 1024,
            Sort::Spray | Sort::Line => 2048,
            Sort::Bubble | Sort::Ball | Sort::Fluff => 4096,
            Sort::Spark | Sort::Star | Sort::Ember => 8192,
        }
    }

    /// Returns its picture, which for a ball only says how it vanishes.
    fn sprite(self) -> Sprite {
        match self {
            Sort::Spray => Sprite::Splash,
            Sort::Ring => Sprite::Ripple,
            Sort::Bubble => Sprite::Bubble,
            Sort::Drop => Sprite::Drop,
            Sort::Sparkle => Sprite::Sparkle,
            Sort::Ball => Sprite::Noise,
            Sort::Fluff => Sprite::Fluff,
            Sort::Line => Sprite::Line,
            Sort::Spark => Sprite::Spark,
            Sort::Star | Sort::Ember | Sort::Glow => Sprite::Star,
            Sort::Rank => Sprite::Rank,
        }
    }

    /// Returns whether the light of the map falls on it, which the game leaves out for some.
    fn is_lit(self) -> bool {
        matches!(self, Sort::Spray | Sort::Ring | Sort::Bubble | Sort::Ball)
    }

    /// Returns whether it only adds light to what is behind it.
    fn is_bright(self) -> bool {
        matches!(self, Sort::Spark | Sort::Star | Sort::Glow)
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
            Sort::Fluff => "fluff",
            Sort::Line => "line",
            Sort::Spark => "spark",
            Sort::Star => "star",
            Sort::Ember => "ember",
            Sort::Glow => "glow",
            Sort::Rank => "rank",
        }
    }

    /// Returns what simulates and shows all particles of this sort.
    fn effect(self) -> EffectAsset {
        let mut module = Module::default();
        module.add_property(GENERATION, 0_u32.into());
        module.add_texture_slot("haze", SlotDimension::D3);
        module.add_texture_slot("picture", SlotDimension::D2);
        let alpha = match self {
            Sort::Ball => AlphaMode::Mask(module.lit(0.5)),
            _ if self.is_bright() => AlphaMode::Add,
            _ => AlphaMode::Blend,
        };
        EffectAsset::new(self.most(), SpawnerSettings::default(), module)
            .with_name(self.function())
            .with_alpha_mode(alpha)
            .with_motion_integration(MotionIntegration::None)
            .init(begin())
            .update(fly())
            .render(look(self))
    }
}

/// Creates the effects of all sorts again when there are other characters, who bring the pictures.
pub(in crate::map) fn create(
    mut commands: Commands,
    cast: Res<Cast>,
    mut seen: Local<u32>,
    mut effects: ResMut<Assets<EffectAsset>>,
    mut meshes: ResMut<Assets<Mesh>>,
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
        let picture = match cast.sprite(sort.sprite()) {
            Some(picture) => picture,
            // The white picture of Bevy lets balls stay solid until their end.
            None if sort == Sort::Ball => Handle::default(),
            // All others would be white squares.
            None => continue,
        };
        let mut particles = commands.spawn((
            sort,
            ParticleEffect::new(effects.add(sort.effect())),
            EffectMaterial {
                images: vec![HAZE, picture],
            },
            EffectProperties::default(),
            SpawnPoints::default(),
            Visibility::Hidden,
            NoFrustumCulling,
            RenderLayers::layer(MAP_LAYER),
        ));
        if sort == Sort::Ball {
            let ball = Sphere::new(0.5).mesh().ico(BALL_DETAIL);
            let ball = ball.expect("so few triangles should fit into a mesh");
            particles.insert(EffectMesh(meshes.add(ball)));
        }
    }
}
