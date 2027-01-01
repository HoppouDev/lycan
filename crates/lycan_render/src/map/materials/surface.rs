//! Has the material for everything on the map but its ground and its water.

use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey, MeshPipelineKey};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, BlendState, CompareFunction, Face, RenderPipelineDescriptor, ShaderType,
    SpecializedMeshPipelineError,
};
use bevy::shader::ShaderRef;
use lycan_map::{Bank, Kind, Plant};

use super::{MARK, blend, clip_shadow, see_through};
use crate::map::contact::CONTACT;
use crate::map::haze::HAZE;

const SHADER: &str = "embedded://lycan_render/map/materials/surface.wesl";
/// Is brighter than anything that the picture can show, like the constant in `light.wesl`.
const ANY_BRIGHTNESS: f32 = 1e4;
/// Is the smallest cutout, with which Bevy still looks for holes.
const HOLES: f32 = 1e-3;

/// Is how something on the map looks.
///
/// Textures that are missing are white.
#[derive(Asset, AsBindGroup, Clone, Debug, TypePath)]
#[bind_group_data(Style)]
#[data(0, Look, binding_array(10))]
#[bindless]
pub(crate) struct Surface {
    look: Look,
    // Shortcut: No texture repeats without this one, so replace it with a white one if a map ever needs that.
    #[sampler(1)]
    #[texture(2)]
    colors: Option<Handle<Image>>,
    #[texture(3)]
    bumps: Option<Handle<Image>>,
    #[texture(4)]
    shade: Option<Handle<Image>>,
    /// Says where the wind is, which color a flower has, how long hair is, or where it reflects the sun.
    #[texture(5)]
    noise: Option<Handle<Image>>,
    /// Is the mask of the wind or of skin, has the colors of flowers, or says how long strands are.
    #[texture(6)]
    extra: Option<Handle<Image>>,
    #[texture(7)]
    colors_1: Option<Handle<Image>>,
    #[texture(8)]
    colors_2: Option<Handle<Image>>,
    #[texture(9)]
    colors_3: Option<Handle<Image>>,
    #[texture(10)]
    bumps_1: Option<Handle<Image>>,
    #[texture(11)]
    bumps_2: Option<Handle<Image>>,
    #[texture(12)]
    bumps_3: Option<Handle<Image>>,
    /// Is only needed by what light goes through, because the haze is drawn before it.
    #[texture(13, dimension = "3d")]
    #[sampler(14)]
    haze: Option<Handle<Image>>,
    /// Has the shadows of what is close.
    #[texture(15)]
    contact: Handle<Image>,
    style: Style,
    /// Is how far the wind can move it in inches.
    sway: f32,
}

/// Has the values of all kinds of materials in the form that shaders need.
///
/// Those that a kind does not have are 0.
#[derive(Clone, Copy, Debug, Default, ShaderType)]
struct Look {
    /// Is multiplied with the texture, and says how much it covers or that its pixels are marked.
    color: Vec4,
    /// Is how much a pixel of the texture has to cover to be seen at all.
    least: f32,
    roughness: f32,
    metalness: f32,
    /// Is the power by which the roughness in the texture with bumps is raised.
    roughness_power: f32,
    /// Is how much dark corners keep the light of the sun away.
    sun_shade: f32,
    /// Is the same for the sun that the surface reflects.
    shine_shade: f32,
    brightest: f32,
    /// Is the color at the bottom of a plant, or at the edge of fur, or the direction to which a fish bends.
    second: Vec3,
    second_power: f32,
    wind_color: Vec3,
    texture_weight: f32,
    /// Are the speed, the size, the strength and the delay of the wind, or the repeats and the randomness of flowers.
    ///
    /// For fish, they are the middle from side to side and in height, the length, and how much they bend.
    /// For fur, they are how far the wind moves the longest hair, and the repeats and the speed of its noise.
    wind: Vec4,
    /// Are the speed, the size and the strength of small movements.
    flutter: Vec4,
    /// Are the middle, the size and the strength of the mask.
    mask: Vec4,
    direction: Vec2,
    offset: Vec2,
    /// Are the repeats, the density, the thickness and the taper of strands.
    ///
    /// For fur, they are the repeats, the darkness, the shortest hair and whether colors are not linear.
    /// For skin, they are the weight of its colors, how much light from all sides colors the shade, and which covers it has.
    /// For fish, they are how much they shine on their own, and the same light.
    strands: Vec4,
    /// Are the shortest strand and how many end early, or how wide the edge of fur is.
    ends: Vec2,
    sharpness: f32,
    /// Are the colors and the repeats of the textures on the bank of a river.
    ///
    /// For skin, they are its darkest and its lightest color, and then those of its ears.
    layers: [Vec4; 4],
    layers_roughness: Vec4,
    /// Are how often the mask of what it reflects repeats, its strength and its power.
    shine: Vec3,
}

/// Says which variant of the shader a material needs.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub(crate) struct Style {
    is_two_sided: bool,
    has_bumps: bool,
    has_shine: bool,
    sways: bool,
    /// Is the name of a special kind in the shader.
    kind: Option<&'static str>,
}

impl From<&Surface> for Look {
    fn from(surface: &Surface) -> Self {
        surface.look
    }
}

impl From<&Surface> for Style {
    fn from(surface: &Surface) -> Self {
        surface.style
    }
}

impl Surface {
    /// Creates the material with the textures of the map.
    pub(crate) fn new(material: &lycan_map::Material, textures: &[Handle<Image>]) -> Self {
        let texture = |number: usize| Some(textures[number].clone());
        let (bumps, shine) = (material.bumps, material.shine);
        let mut color = Vec4::from_array(material.color);
        // What light goes through needs its own alpha to blend.
        if material.is_exempt && (material.cutout.is_some() || color.w >= 1.0) {
            color.w = MARK;
        }
        let mut surface = Surface {
            look: Look {
                color,
                least: material.cutout.unwrap_or(0.0),
                roughness: material.roughness,
                metalness: material.metalness,
                roughness_power: bumps.map_or(1.0, |bumps| bumps.power),
                sun_shade: material.sun_shade,
                shine_shade: material.shine_shade,
                brightest: material.brightest.unwrap_or(ANY_BRIGHTNESS),
                shine: shine.map_or(Vec3::ZERO, |shine| {
                    vec3(shine.repeats, shine.strength, shine.power)
                }),
                ..default()
            },
            colors: material.texture.and_then(texture),
            bumps: bumps.and_then(|bumps| texture(bumps.texture)),
            shade: material.shade.and_then(texture),
            noise: shine.and_then(|shine| texture(shine.mask?)),
            extra: None,
            colors_1: None,
            colors_2: None,
            colors_3: None,
            bumps_1: None,
            bumps_2: None,
            bumps_3: None,
            haze: (color.w < 1.0).then_some(HAZE),
            contact: CONTACT,
            style: Style {
                is_two_sided: material.is_two_sided,
                has_bumps: bumps.is_some(),
                has_shine: shine.is_some(),
                ..default()
            },
            sway: 0.0,
        };
        surface.style.kind = surface.specialize_for(&material.kind, &texture);
        surface
    }

    /// Lets what it covers hang down by the tag of its mesh, as lines do.
    pub(crate) fn hanging(mut self) -> Self {
        self.style.kind = Some("LINE");
        self
    }

    /// Takes over what only one kind of material has, and returns its name in the shader.
    fn specialize_for(
        &mut self,
        kind: &Kind,
        texture: &dyn Fn(usize) -> Option<Handle<Image>>,
    ) -> Option<&'static str> {
        let look = &mut self.look;
        match kind {
            Kind::Plain | Kind::Glass(_) | Kind::Water(_) | Kind::Face(_) | Kind::Wings(_) => None,
            Kind::Skin(skin) => {
                let [darkest, lightest] = skin.skin;
                let [ear, lightest_ear] = skin.ears;
                look.layers = [darkest, lightest, ear, lightest_ear]
                    .map(|color| Vec3::from_array(color).extend(0.0));
                let [top, bottom] = skin.covers.map(|cover| f32::from(cover.is_some()));
                look.strands = vec4(skin.weight, skin.ambience, top, bottom);
                self.extra = texture(skin.mask);
                [self.colors_1, self.colors_2] = skin.covers.map(|cover| texture(cover?));
                Some("SKIN")
            }
            Kind::Fish(fish) => {
                let bend = fish.bend;
                let [x, z] = bend.middle;
                look.wind = vec4(x, z, bend.length, bend.strength);
                look.second = bend.toward.into();
                look.strands = vec4(0.0, fish.ambience, 0.0, 0.0);
                if let Some(glow) = fish.glow {
                    look.strands.x = fish.glow_strength;
                    self.extra = texture(glow);
                }
                if let Some(shimmer) = fish.shimmer {
                    look.layers[0] = shimmer.edges.into();
                    look.layers[1] = shimmer.waves.into();
                    look.layers[2] = Vec3::from_array(shimmer.rim).extend(shimmer.rim_shape[1]);
                    let [color, own] = shimmer.strength;
                    look.layers[3] = vec4(color, own, shimmer.rim_shape[0], 0.0);
                    self.colors_1 = texture(shimmer.colors);
                    self.colors_2 = texture(shimmer.noise);
                }
                Some("FISH")
            }
            Kind::Unlit => Some("UNLIT"),
            Kind::Plant(plant) => {
                self.specialize_for_plant(plant, texture);
                Some("PLANT")
            }
            Kind::Varied(varied) => {
                look.wind = vec4(varied.repeats, varied.randomness, 0.0, 0.0);
                look.offset = varied.offset.into();
                self.noise = texture(varied.noise);
                self.extra = texture(varied.colors);
                Some("VARIED")
            }
            Kind::Fuzz(fuzz) => {
                look.strands = vec4(fuzz.repeats, fuzz.density, fuzz.thickness, fuzz.taper);
                look.ends = vec2(fuzz.shortest, fuzz.ends);
                look.least = HOLES;
                self.extra = texture(fuzz.heights);
                Some("FUZZ")
            }
            Kind::Fur(fur) => {
                look.second = fur.rim.into();
                look.second_power = fur.rim_power;
                let is_curved = f32::from(fur.is_curved);
                look.strands = vec4(fur.repeats, fur.darkness, fur.shortest, is_curved);
                look.ends = vec2(fur.rim_width.max(1e-3), 0.0);
                look.least = HOLES;
                self.noise = texture(fur.noise);
                self.bumps = fur.bumps.and_then(texture);
                self.style.has_bumps = self.bumps.is_some();
                if let Some(breeze) = &fur.breeze {
                    look.wind = vec4(breeze.push, breeze.repeats, breeze.pace, 0.0);
                    self.extra = texture(breeze.noise);
                    self.style.sways = true;
                    self.sway = breeze.push.abs();
                }
                Some("FUR")
            }
            Kind::Bank(bank) => {
                self.specialize_for_bank(bank, texture);
                Some("BANK")
            }
        }
    }

    fn specialize_for_plant(
        &mut self,
        plant: &Plant,
        texture: &dyn Fn(usize) -> Option<Handle<Image>>,
    ) {
        let look = &mut self.look;
        look.second = plant.bottom.into();
        look.second_power = plant.bottom_power;
        look.texture_weight = plant.texture_weight;
        // Without any wind, it has its own color.
        look.wind_color = look.color.truncate();
        look.wind = Vec4::Y;
        if let Some(wind) = &plant.wind {
            look.wind_color = plant.wind_color.into();
            look.wind = vec4(wind.speed, wind.size, wind.push, wind.delay);
            look.flutter = vec4(wind.flutter_speed, wind.flutter_size, wind.flutter, 0.0);
            look.direction = wind.direction.into();
            let [x, y] = wind.mask_middle;
            look.mask = vec4(x, y, wind.mask_size, wind.mask_strength);
            self.noise = texture(wind.noise);
            self.extra = texture(wind.mask);
            self.style.sways = wind.push != 0.0;
            // The mask can turn the wind by half of its strength in both directions.
            let turn = look.direction.length() + wind.mask_strength.abs() * 0.5_f32.sqrt();
            self.sway = wind.push.abs() * turn * (1.0 + wind.flutter.abs());
        }
    }

    fn specialize_for_bank(
        &mut self,
        bank: &Bank,
        texture: &dyn Fn(usize) -> Option<Handle<Image>>,
    ) {
        let look = &mut self.look;
        let layers = bank.layers;
        look.sharpness = bank.sharpness;
        look.layers = layers.map(|layer| Vec3::from_array(layer.color).extend(layer.repeats));
        look.layers_roughness = Vec4::from_array(layers.map(|layer| layer.roughness));
        [
            &mut self.colors,
            &mut self.colors_1,
            &mut self.colors_2,
            &mut self.colors_3,
        ]
        .into_iter()
        .zip(layers)
        .for_each(|(slot, layer)| *slot = texture(layer.colors));
        [
            &mut self.bumps,
            &mut self.bumps_1,
            &mut self.bumps_2,
            &mut self.bumps_3,
        ]
        .into_iter()
        .zip(layers)
        .for_each(|(slot, layer)| *slot = texture(layer.bumps));
    }

    /// Returns how far the wind can move it in inches.
    pub(crate) fn sway(&self) -> f32 {
        self.sway
    }
}

impl Material for Surface {
    fn vertex_shader() -> ShaderRef {
        SHADER.into()
    }

    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn prepass_vertex_shader() -> ShaderRef {
        SHADER.into()
    }

    fn prepass_fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        match self.look {
            Look { least, .. } if least > 0.0 => AlphaMode::Mask(least),
            Look { color, .. } if color.w < 1.0 => AlphaMode::Blend,
            _ => AlphaMode::Opaque,
        }
    }

    fn specialize(
        _: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &MeshVertexBufferLayoutRef,
        key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        let style = key.bind_group_data;
        clip_shadow(descriptor, key.mesh_key);
        descriptor.primitive.cull_mode = match style.is_two_sided {
            true => None,
            false => Some(Face::Back),
        };
        let names = [
            style.kind,
            style.has_bumps.then_some("BUMPS"),
            style.has_shine.then_some("SHINE"),
            style.sways.then_some("SWAYS"),
            (key.mesh_key)
                .contains(MeshPipelineKey::UNCLIPPED_DEPTH_ORTHO)
                .then_some("SHADOW"),
        ];
        for name in names.into_iter().flatten() {
            descriptor.vertex.shader_defs.push(name.into());
            if let Some(fragment) = &mut descriptor.fragment {
                fragment.shader_defs.push(name.into());
            }
        }
        // The pass for the depth has cut all holes already, so only its pixels are left to color.
        let is_for_depth = descriptor
            .vertex
            .shader_defs
            .contains(&"PREPASS_PIPELINE".into());
        if is_for_depth {
            return Ok(());
        }
        let way = key.mesh_key & MeshPipelineKey::BLEND_RESERVED_BITS;
        if way != MeshPipelineKey::BLEND_OPAQUE {
            blend(descriptor, see_through(BlendState::ALPHA_BLENDING.color));
            if let Some(fragment) = &mut descriptor.fragment {
                fragment.shader_defs.push("BLENDED".into());
            }
        } else if let Some(depth) = &mut descriptor.depth_stencil {
            depth.depth_compare = Some(CompareFunction::Equal);
            depth.depth_write_enabled = Some(false);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    /// Graphics cards that can't bind all materials together get this part of the shader, and few computers have one.
    #[test]
    fn every_number_of_a_material_has_a_binding() {
        let shader = include_str!("surface.wesl");
        let between = |start: &str, end: &str| {
            let (_, rest) = shader.split_once(start).unwrap();
            rest.split_once(end).unwrap().0
        };
        let fields = between("struct Numbers {", "}").matches(": u32").count();
        let numbers = between("const own: Numbers = Numbers(", ")").split(", ");
        let expected = (0..fields).map(|number| format!("{number}u"));
        assert!(numbers.eq(expected));
    }
}
