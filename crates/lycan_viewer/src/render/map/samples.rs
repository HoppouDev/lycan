//! Makes up maps for tests.

use bevy::prelude::*;
use lycan_map::Light;
use lycan_recording::METERS;

use super::land::Land;
use super::ready::{Ready, Shape, Standing, image};

/// Returns something white without a texture.
fn surface() -> lycan_map::Material {
    lycan_map::Material {
        color: [1.0; 4],
        texture: None,
        cutout: None,
        is_two_sided: false,
        casts_shadow: true,
        is_shiny: false,
        roughness: 1.0,
        metalness: 0.0,
        bumps: None,
        shade: None,
        sun_shade: 0.0,
        brightest: None,
        kind: lycan_map::Kind::Plain,
    }
}

/// Returns a texture that only has this number.
fn pixel(number: [u8; 4]) -> Image {
    let pixels = lycan_map::Pixels {
        content: lycan_map::Content::Numbers,
        layout: lycan_map::Layout::Flat,
        size: [1, 1],
        format: lycan_map::Format::Rgba8,
        levels: 1,
    };
    let texture = lycan_map::Texture::new(pixels, number.to_vec());
    image(texture.expect("a single pixel should be a valid texture"))
}

/// Returns a round shape with this material.
fn ball(material: usize) -> Shape {
    Shape {
        forms: vec![(Sphere::new(0.5).mesh().uv(48, 24), 0.0)],
        material,
    }
}

/// Returns clear water that only lets green through, and has one texture for everything.
fn green() -> lycan_map::Water {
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

impl Land {
    /// Returns a map of round shapes, each with its middle and its size in meters.
    ///
    /// All of them are copies of one shape, and those that are marked are outside.
    pub(crate) fn of(shapes: &[(Vec3, Vec3, bool)]) -> Self {
        // On a map, z is up and north is the other way.
        let copies = shapes.iter().map(|(place, size, is_outside)| {
            let place = vec3(place.x, -place.z, place.y) / METERS;
            let size = vec3(size.x, size.z, size.y) / METERS;
            let place = Transform::from_translation(place).with_scale(size);
            Standing {
                shape: 0,
                place,
                is_outside: *is_outside,
            }
        });
        let ready = Ready {
            images: Vec::new(),
            materials: vec![surface()],
            shapes: vec![ball(0)],
            copies: copies.collect(),
            ground: None,
            low: Vec3::splat(-10.0),
            high: Vec3::splat(10.0),
            light: Light::default(),
            sky: None,
        };
        let mut land = Land::default();
        land.show(Box::new(ready));
        land
    }

    /// Returns a round shape in the middle, with green water high above it or without.
    pub(crate) fn pond(has_water: bool) -> Self {
        let bed = (Vec3::ZERO, Vec3::splat(4.0), false);
        let water = (vec3(0.0, 4.0, 0.0), vec3(20.0, 0.1, 20.0), false);
        Land::of(&[bed, water]).with(|ready| {
            if !has_water {
                ready.copies.pop();
                return;
            }
            // This looks straight up.
            ready.images.push(pixel([128, 128, 255, 255]));
            ready.materials.push(lycan_map::Material {
                kind: lycan_map::Kind::Water(Box::new(green())),
                ..surface()
            });
            ready.shapes.push(ball(1));
            ready.copies[1].shape = 1;
        })
    }

    /// Returns the same map with another light and with shapes of another color.
    pub(crate) fn lit(self, light: Light, color: [f32; 3]) -> Self {
        self.with(|ready| {
            ready.light = light;
            ready.materials[0].color = Vec3::from_array(color).extend(1.0).to_array();
        })
    }

    /// Returns the same map with shapes that are plants, which get this color in the wind.
    pub(crate) fn windy(self, color: [f32; 3]) -> Self {
        self.with(|ready| {
            ready.images.push(pixel([255; 4]));
            ready.materials[0].kind = lycan_map::Kind::Plant(lycan_map::Plant {
                bottom: [1.0; 3],
                bottom_power: 1.0,
                wind_color: color,
                texture_weight: 1.0,
                wind: Some(lycan_map::Wind {
                    noise: 0,
                    mask: 0,
                    direction: [0.0; 2],
                    speed: 1.0,
                    size: 1.0,
                    push: 0.0,
                    flutter_speed: 1.0,
                    flutter_size: 1.0,
                    flutter: 0.0,
                    mask_middle: [0.0; 2],
                    mask_size: 1.0,
                    mask_strength: 0.0,
                    delay: 0.0,
                }),
            });
        })
    }

    /// Changes a map that nobody took yet.
    fn with(mut self, change: impl FnOnce(&mut Ready)) -> Self {
        if let Some(ready) = &mut self.next {
            change(ready);
        }
        self
    }
}
