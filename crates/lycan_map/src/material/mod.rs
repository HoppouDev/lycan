//! Reads materials, and what the shaders of the game need to know about them.

mod bank;
mod face;
mod fish;
mod fur;
mod fuzz;
mod glass;
mod paint;
mod plant;
mod settings;
mod skin;
mod standard;
mod varied;
mod water;
mod wings;

pub use self::bank::{Bank, BankLayer};
pub use self::face::{Face, Pictures, Tile};
pub use self::fish::{Bend, Fish, Shimmer};
pub use self::fur::{Breeze, Fur};
pub use self::fuzz::Fuzz;
pub use self::glass::Glass;
pub(crate) use self::paint::{Paint, sky};
pub use self::plant::{Plant, Wind};
pub use self::skin::Skin;
pub use self::varied::Varied;
pub use self::water::{Flow, Water};
pub use self::wings::Wings;
use crate::texture::Content;

/// Is the color of earth, for materials that are missing in the files of the map.
const MISSING: [f32; 4] = [0.13, 0.09, 0.05, 1.0];
/// Is how much a pixel has to cover to be seen, if a material with holes does not say it.
const CUTOUT: f32 = 0.5;

/// Says how the surface of a mesh looks, with numbers of textures.
#[derive(Clone, Debug, PartialEq)]
pub struct Material<T = usize> {
    /// Is a linear color that is multiplied with the texture, and how much it covers.
    pub color: [f32; 4],
    /// Has its colors, if there is a texture for them.
    pub texture: Option<T>,
    /// Is how much a pixel of the texture has to cover to be seen at all.
    pub cutout: Option<f32>,
    /// Says whether it is seen from behind too.
    pub is_two_sided: bool,
    /// Says whether it keeps the sun from what is behind it.
    pub casts_shadow: bool,
    /// Is how much it blurs what it reflects from 0 to 1, if no bumps say it.
    pub roughness: f32,
    /// Is how much it reflects like metal from 0 to 1.
    pub metalness: f32,
    /// Are its bumps, if it has any.
    pub bumps: Option<Bumps<T>>,
    /// Says how much light arrives in dark corners.
    pub shade: Option<T>,
    /// Is how much dark corners also keep the light of the sun away, from 0 to 1.
    pub sun_shade: f32,
    /// Is the same for the sun that it reflects.
    pub shine_shade: f32,
    /// Says where it reflects the sun, if its roughness does not say all about that.
    pub shine: Option<Shine<T>>,
    /// Is the brightest it can look, if it has a limit.
    pub brightest: Option<f32>,
    /// Says whether it keeps more of its colors in the end, as [`Light::exemption`](crate::Light::exemption) says.
    pub is_exempt: bool,
    /// Says what else the game does with it.
    pub kind: Kind<T>,
}

/// Is a texture with bumps.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bumps<T = usize> {
    /// Has the direction folded into two numbers, and the roughness in the third one.
    pub texture: T,
    /// Is the power by which the roughness is raised.
    pub power: f32,
}

/// Says where a surface reflects the sun, and how strongly.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shine<T = usize> {
    /// Is how much each place reflects in red, or nothing if all of it does.
    pub mask: Option<T>,
    /// Is how often the mask repeats.
    pub repeats: f32,
    /// Is multiplied with what it reflects.
    pub strength: f32,
    /// Is the power by which that is raised.
    pub power: f32,
}

/// Says which shader of the game a material has.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind<T = usize> {
    /// Has nothing special.
    Plain,
    /// Is grass, a leaf or another plant in the wind.
    Plant(Plant<T>),
    /// Is a flower that has another color in each place.
    Varied(Varied<T>),
    /// Is the fuzz on moss, which has many layers with holes above each other.
    Fuzz(Fuzz<T>),
    /// Is fur, which has such layers too.
    Fur(Fur<T>),
    /// Is the bank of a river, where corners mix four textures by their colors.
    Bank(Box<Bank<T>>),
    /// Bends what is behind it.
    Glass(Glass),
    /// Is the body of a player.
    Skin(Skin<T>),
    /// Is the face of a player.
    Face(Box<Face<T>>),
    /// Is the skin of a fish.
    Fish(Fish<T>),
    /// Always looks the same, whatever light falls on it.
    Unlit,
    /// Is water, for which the color of the material is only a simpler form.
    Water(Box<Water<T>>),
    /// Are the wings of an insect that flies.
    Wings(Wings),
}

impl<T> Default for Material<T> {
    fn default() -> Self {
        Material {
            color: MISSING,
            texture: None,
            cutout: None,
            is_two_sided: false,
            casts_shadow: true,
            roughness: 1.0,
            metalness: 0.0,
            bumps: None,
            shade: None,
            sun_shade: 0.0,
            shine_shade: 1.0,
            shine: None,
            brightest: None,
            is_exempt: false,
            kind: Kind::Plain,
        }
    }
}

impl<T> Material<T> {
    /// Replaces all textures, and leaves out what needs one without a replacement.
    pub(crate) fn with<U>(&self, find: &mut impl FnMut(&T, Content) -> Option<U>) -> Material<U> {
        let kind = self.kind.with(find);
        Material {
            color: match (&self.kind, &kind) {
                // A face without its pictures would hide the head behind it.
                (Kind::Face(_), None) => [0.0; 4],
                _ => self.color,
            },
            texture: self
                .texture
                .as_ref()
                .and_then(|name| find(name, Content::Colors)),
            cutout: self.cutout,
            is_two_sided: self.is_two_sided,
            casts_shadow: self.casts_shadow,
            roughness: self.roughness,
            metalness: self.metalness,
            bumps: self.bumps.as_ref().and_then(|bumps| {
                Some(Bumps {
                    texture: find(&bumps.texture, Content::Numbers)?,
                    power: bumps.power,
                })
            }),
            shade: self
                .shade
                .as_ref()
                .and_then(|name| find(name, Content::Numbers)),
            sun_shade: self.sun_shade,
            shine_shade: self.shine_shade,
            shine: self.shine.as_ref().map(|shine| Shine {
                mask: shine
                    .mask
                    .as_ref()
                    .and_then(|name| find(name, Content::Numbers)),
                repeats: shine.repeats,
                strength: shine.strength,
                power: shine.power,
            }),
            brightest: self.brightest,
            is_exempt: self.is_exempt,
            kind: kind.unwrap_or(Kind::Plain),
        }
    }
}

impl<T> Kind<T> {
    /// Replaces all textures, or returns nothing if one that is needed has no replacement.
    fn with<U>(&self, find: &mut impl FnMut(&T, Content) -> Option<U>) -> Option<Kind<U>> {
        Some(match self {
            Kind::Plain => Kind::Plain,
            Kind::Plant(plant) => Kind::Plant(plant.with(find)),
            Kind::Varied(varied) => Kind::Varied(varied.with(find)?),
            Kind::Fuzz(fuzz) => Kind::Fuzz(fuzz.with(find)?),
            Kind::Fur(fur) => Kind::Fur(fur.with(find)?),
            Kind::Bank(bank) => Kind::Bank(Box::new(bank.with(find)?)),
            Kind::Glass(glass) => Kind::Glass(*glass),
            Kind::Skin(skin) => Kind::Skin(skin.with(find)?),
            Kind::Face(face) => Kind::Face(Box::new(face.with(find)?)),
            Kind::Fish(fish) => Kind::Fish(fish.with(find)),
            Kind::Unlit => Kind::Unlit,
            Kind::Water(water) => Kind::Water(Box::new(water.with(find)?)),
            Kind::Wings(wings) => Kind::Wings(*wings),
        })
    }
}
