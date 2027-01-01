//! Makes up maps for tests.

use bevy::asset::RenderAssetUsages;
use bevy::image::ToExtents;
use bevy::math::Affine3A;
use bevy::mesh::VertexAttributeValues;
use bevy::prelude::*;
use bevy::render::render_resource::{TextureDimension, TextureFormat};
use lycan_map::{
    Air, Animations, Bind, Body, Bone, Catch, Clouds, Collider, Corners, Dewdrop, Drive, Form,
    Grip, Hold, Joint, Keeper, Light, Limb, Obstacle, Piece, Placement, Ragdoll, Rain, Skinned,
    Solid, Swing, Thing, Wardrobe, Weather,
};
use lycan_recording::METERS;

use super::characters::Costumes;
use super::heights::Heights;
use super::land::Land;
use super::ready::{Ground, Ready, Shape, Standing, image};
use super::repaint::Repaint;

/// Are the tiles of a sheet that have the pictures of a face, in the order of `faces`.
const FACE: [u32; 6] = [5, 0, 10, 15, 3, 12];

/// Returns something white without a texture.
fn surface() -> lycan_map::Material {
    lycan_map::Material {
        color: [1.0; 4],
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
        kind: lycan_map::Kind::Plain,
    }
}

/// Returns a square texture whose pixels have the numbers that `color` returns.
fn picture(side: u32, content: lycan_map::Content, color: impl Fn([u32; 2]) -> [u8; 4]) -> Image {
    image(texture(side, content, color))
}

fn texture(
    side: u32,
    content: lycan_map::Content,
    color: impl Fn([u32; 2]) -> [u8; 4],
) -> lycan_map::Texture {
    let pixels = lycan_map::Pixels {
        content,
        layout: lycan_map::Layout::Flat,
        size: [side; 2],
        format: lycan_map::Format::Rgba8,
        levels: 1,
    };
    let colors = (0..side * side).flat_map(|pixel| color([pixel % side, pixel / side]));
    let texture = lycan_map::Texture::new(pixels, colors.collect());
    texture.expect("a square picture should be a valid texture")
}

/// Returns a texture that only has this number.
fn pixel(number: [u8; 4]) -> Image {
    picture(1, lycan_map::Content::Numbers, |_| number)
}

/// Returns 36 blue pictures of a splash, in columns of eight like those of the game.
///
/// Cells without a picture are red, but not at their edge, because their neighbors blend with it.
fn sheet() -> Image {
    picture(32, lycan_map::Content::Colors, |[x, y]| {
        let is_empty = x / 4 * 8 + y / 4 >= 36;
        let is_inside = [x, y].iter().all(|at| (1..3).contains(&(at % 4)));
        match is_empty && is_inside {
            true => [255, 0, 0, 255],
            false => [0, 0, 255, 255],
        }
    })
}

/// Returns a sheet with the pictures of a face and those of other faces, which are green.
///
/// Around the middle of each height, the columns of a picture have what [`Land::face`] says.
fn faces() -> Image {
    // Each has its columns, and the color that they have there.
    let layers: [(&[u32], [u8; 4]); 6] = [
        // These are the eyes, their mask, the irises, the cheeks, the mouth and the eyebrows.
        (&[9, 10, 11], [255; 4]),
        (&[9, 10, 12, 13, 14], [255; 4]),
        (&[10, 11], [255; 4]),
        (&[9, 12, 13], [255, 255, 255, 128]),
        (&[13, 14], [255, 128, 0, 255]),
        (&[14], [255; 4]),
    ];
    picture(256, lycan_map::Content::Colors, |[x, y]| {
        // Columns are wider than a pixel, because neighbors blend with each other.
        let [x, y] = [x / 4, y / 4];
        let tile = y / 16 * 4 + x / 16;
        let Some((columns, color)) = FACE.iter().position(|own| *own == tile).map(|i| layers[i])
        else {
            return [0, 255, 0, 255];
        };
        match columns.contains(&(x % 16)) && (4..12).contains(&(y % 16)) {
            true => color,
            false => [0; 4],
        }
    })
}

/// Returns a picture of what is around something, with one color for each side.
fn surroundings(sides: [[u8; 4]; 6]) -> Image {
    let pixels = lycan_map::Pixels {
        content: lycan_map::Content::Colors,
        layout: lycan_map::Layout::Cube,
        size: [1, 1],
        format: lycan_map::Format::Rgba8,
        levels: 1,
    };
    let texture = lycan_map::Texture::new(pixels, sides.concat());
    image(texture.expect("six pixels should be a valid texture"))
}

impl Repaint {
    /// Returns a single texture with this color.
    pub fn plain(color: [u8; 4]) -> Self {
        Repaint::new(vec![texture(1, lycan_map::Content::Colors, |_| color)])
    }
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

/// Returns a plant that gets this color in the wind, which pushes it to the west by so many inches.
///
/// The wind goes once through its texture every 4 seconds, and is the same everywhere.
fn plant(wind_color: [f32; 3], noise: usize, push: f32) -> lycan_map::Kind {
    lycan_map::Kind::Plant(lycan_map::Plant {
        bottom: [1.0; 3],
        bottom_power: 1.0,
        wind_color,
        texture_weight: 1.0,
        wind: Some(lycan_map::Wind {
            noise,
            mask: noise,
            direction: [1.0, 0.0],
            speed: 2.5e5,
            size: 1e6,
            push,
            flutter_speed: 1.0,
            flutter_size: 1.0,
            flutter: 0.0,
            mask_middle: [0.0; 2],
            mask_size: 1.0,
            mask_strength: 0.0,
            delay: 0.0,
        }),
    })
}

impl Land {
    /// Returns a map of round shapes, each with its middle and its size in meters.
    ///
    /// All of them are copies of one shape, and those that are marked are outside.
    pub fn of(shapes: &[(Vec3, Vec3, bool)]) -> Self {
        // On a map, z is up and north is the other way.
        let copies = shapes.iter().enumerate();
        let copies = copies.map(|(number, (place, size, is_outside))| {
            let place = vec3(place.x, -place.z, place.y) / METERS;
            let size = vec3(size.x, size.z, size.y) / METERS;
            let place = Transform::from_translation(place).with_scale(size);
            Standing {
                shape: 0,
                place,
                object: Some(number),
                is_outside: *is_outside,
                casts_shadow: true,
            }
        });
        let copies: Vec<_> = copies.collect();
        let objects = copies.iter().enumerate();
        let objects = objects.map(|(number, copy)| lycan_map::Object {
            name: format!("ball {number}"),
            within: "Balls".to_owned(),
            parent: None,
            place: copy.place.translation,
            turn: copy.place.rotation,
            scale: copy.place.scale,
            // People bump into balls as they look.
            obstacles: vec![Obstacle {
                form: Form::Shown,
                is_trigger: false,
            }],
            ids: Some(lycan_map::Ids {
                object: (number as u128).to_le_bytes(),
                local: Affine3A::IDENTITY,
                models: Vec::new(),
                colliders: Vec::new(),
                landscape: None,
            }),
        });
        let ready = Ready {
            images: Vec::new(),
            materials: vec![surface()],
            shapes: vec![ball(0)],
            objects: objects.collect(),
            copies,
            ground: None,
            low: Vec3::splat(-10.0),
            high: Vec3::splat(10.0),
            light: Light::default(),
            sky: None,
            probes: Vec::new(),
            dandelions: Vec::new(),
            keepers: Vec::new(),
            weather: None,
            heights: Heights::new(Vec3::splat(-400.0), Vec3::splat(400.0)),
        };
        let mut land = Land::default();
        land.show(Box::new(ready));
        land
    }

    /// Returns flat gray ground, where shoes leave a dark bowl of 8 inches.
    pub fn sandy() -> Self {
        Land::of(&[]).with(|ready| {
            let bowl = |[x, y]: [u32; 2]| {
                let away = vec2(x as f32 - 31.5, y as f32 - 31.5).length() / 28.0;
                let height = (away * away).min(1.0);
                [(height * 255.0) as u8; 4]
            };
            let inside = |[x, y]: [u32; 2]| {
                let away = vec2(x as f32 - 31.5, y as f32 - 31.5).length();
                [0, 0, 0, if away < 28.0 { 255 } else { 0 }]
            };
            ready.images = vec![
                pixel([128, 128, 128, 255]),
                pixel([128, 128, 128, 255]),
                picture(64, lycan_map::Content::Colors, inside),
                pixel([128, 128, 255, 255]),
                picture(64, lycan_map::Content::Numbers, bowl),
            ];
            let layer = lycan_map::Layer {
                colors: 0,
                bumps: 1,
                repeats: 1.0,
                flatness: 1.0,
                height: 1.0,
                is_soft: true,
            };
            let shoe = lycan_map::Print {
                colors: 2,
                bumps: 3,
                heights: 4,
                shades: None,
                shade: [1.0, 0.0, 1.0],
                size: [8.0; 2],
                depth: 0.25,
                strength: 1.0,
            };
            ready.ground = Some(Ground {
                tiles: vec![Plane3d::new(Vec3::Z, Vec2::splat(400.0)).mesh().build()],
                cover: Image::new(
                    UVec2::ONE.to_extents(),
                    TextureDimension::D2,
                    vec![0; 4],
                    TextureFormat::R32Uint,
                    RenderAssetUsages::RENDER_WORLD,
                ),
                layers: [layer; 8],
                sharpness: None,
                prints: [None, Some(shoe)],
                soil: None,
            });
        })
    }

    /// Returns a round shape in the middle, with green water high above it.
    pub fn pond() -> Self {
        Land::below(lycan_map::Material {
            kind: lycan_map::Kind::Water(Box::new(green())),
            ..surface()
        })
    }

    /// Returns a round shape in the middle, with green glass high above it.
    pub fn window() -> Self {
        Land::below(lycan_map::Material {
            color: [0.0, 0.2, 0.0, 1.0],
            roughness: 0.1,
            kind: lycan_map::Kind::Glass(lycan_map::Glass {
                absorption: 0.5,
                blur: 0.5,
                refraction: 1.03,
            }),
            ..surface()
        })
    }

    /// Returns a round shape in the middle, below a flat plant that a strong wind pushes aside every 4 seconds.
    pub fn crown() -> Self {
        Land::below(surface()).with(|ready| {
            let first = ready.images.len();
            // Textures only repeat with one that has colors.
            ready.images.push(pixel([255; 4]));
            let halves = |[x, _]: [u32; 2]| [if x == 0 { 0 } else { 255 }; 4];
            ready
                .images
                .push(picture(2, lycan_map::Content::Numbers, halves));
            ready.materials[1].texture = Some(first);
            ready.materials[1].kind = plant([1.0; 3], first + 1, 40.0 / METERS);
        })
    }

    /// Returns a round shape in the middle, below something flat with this material.
    fn below(material: lycan_map::Material) -> Self {
        let bed = (Vec3::ZERO, Vec3::splat(4.0), false);
        let water = (vec3(0.0, 4.0, 0.0), vec3(20.0, 0.1, 20.0), false);
        Land::of(&[bed, water]).with(|ready| {
            // This looks straight up.
            ready.images.push(pixel([128, 128, 255, 255]));
            ready.materials.push(material);
            ready.shapes.push(ball(1));
            ready.copies[1].shape = 1;
        })
    }

    /// Returns a round mirror in the middle, which reflects a picture that is only green above.
    ///
    /// A black picture can be in front of it.
    pub fn mirror(is_covered: bool) -> Self {
        Land::of(&[(Vec3::ZERO, Vec3::splat(4.0), false)]).with(|ready| {
            let [black, green, red] = [[0, 0, 0, 255], [0, 255, 0, 255], [255, 0, 0, 255]];
            let sides = [black, black, black, black, green, red];
            ready.images.push(surroundings(sides));
            ready.light.sky_color = [0.0; 3];
            ready.light.sun_color = [0.0; 3];
            ready.materials[0].metalness = 1.0;
            ready.materials[0].roughness = 0.0;
            let probe = |picture| lycan_map::Probe {
                place: default(),
                low: Vec3::splat(-1000.0),
                high: Vec3::splat(1000.0),
                fade: 10.0,
                picture,
            };
            if is_covered {
                ready.probes.push(probe(None));
            }
            ready.probes.push(probe(Some(0)));
        })
    }

    /// Returns the same map below a green sky, with these weathers by their names.
    ///
    /// Mist is everywhere, clouds, drops and rings are white, and splashes are blue.
    /// Rain ends on water in the middle of the height.
    /// A single drop of red dew is 3 m above the middle.
    pub fn in_air(self, kinds: &[(&str, Air)]) -> Self {
        self.with(|ready| {
            ready.sky = Some(ready.images.len());
            ready.images.push(surroundings([[0, 255, 0, 255]; 6]));
            ready.weather =
                Weather::new(kinds.iter().map(|(name, air)| ((*name).to_owned(), *air)));
            if let Some(weather) = &mut ready.weather {
                weather.mist = Some([Vec3::splat(-1e6), Vec3::splat(1e6)]);
                weather.blur = Some([0.0; 2]);
                let place = vec3(0.0, 0.0, 3.0) / METERS;
                weather.dew.push(Dewdrop {
                    placement: Placement {
                        shape: ready.shapes.len(),
                        place,
                        turn: Quat::IDENTITY,
                        scale: Vec3::splat(1.0 / METERS),
                        object: None,
                        is_outside: false,
                        casts_shadow: false,
                    },
                    group: 0,
                    middle: place,
                    reach: 1.0 / METERS,
                });
                ready.shapes.push(ball(ready.materials.len()));
                ready.materials.push(lycan_map::Material {
                    kind: lycan_map::Kind::Glass(lycan_map::Glass {
                        absorption: 1.0,
                        blur: 0.0,
                        refraction: 1.0,
                    }),
                    color: [1.0, 0.0, 0.0, 1.0],
                    ..surface()
                });
                weather.clouds = Some(Clouds {
                    picture: ready.images.len(),
                    middle: Vec3::ZERO,
                });
                weather.rain = Some(Rain {
                    drop: ready.images.len(),
                    splash: Some(ready.images.len() + 1),
                    ripple: Some(ready.images.len()),
                    drips: Vec::new(),
                });
                ready.images.push(pixel([255; 4]));
                ready.images.push(sheet());
                let corners = [[-9e3, -9e3], [9e3, -9e3], [0.0, 9e3]];
                ready
                    .heights
                    .fill(corners.map(|[x, y]| vec3(x, y, 0.0)), true);
            }
        })
    }

    /// Returns the same map with another light and with shapes of another color.
    pub fn lit(self, light: Light, color: [f32; 3]) -> Self {
        self.with(|ready| {
            ready.light = light;
            ready.materials[0].color = Vec3::from_array(color).extend(1.0).to_array();
        })
    }

    /// Returns the same map with shapes that have a texture, which is white.
    pub fn textured(self) -> Self {
        self.with(|ready| {
            ready.images.extend(Repaint::plain([255; 4]).0);
            ready.materials[0].texture = Some(0);
        })
    }

    /// Returns the same map with shapes that keep more of their own colors in the end.
    pub fn marked(self) -> Self {
        self.with(|ready| ready.materials[0].is_exempt = true)
    }

    /// Returns the same map with shapes that have skin above and an ear below.
    ///
    /// Clothes can hide the skin.
    pub fn tanned(self, is_dressed: bool) -> Self {
        self.with(|ready| {
            let halves = |above, below| {
                picture(16, lycan_map::Content::Numbers, move |[_, y]| {
                    if y < 8 { above } else { below }
                })
            };
            ready
                .images
                .push(halves([255, 0, 128, 255], [0, 255, 128, 255]));
            ready.images.push(halves([255; 4], [0; 4]));
            ready.materials[0] = lycan_map::Material {
                cutout: Some(0.5),
                brightest: Some(1.0),
                is_exempt: true,
                kind: lycan_map::Kind::Skin(lycan_map::Skin {
                    mask: 0,
                    weight: 1.0,
                    skin: [[0.4, 0.6, 0.8], [1.0, 0.8, 0.6]],
                    ears: [[0.9, 0.2, 0.5], [0.5, 0.6, 0.9]],
                    ambience: 0.7,
                    covers: [is_dressed.then_some(1), None],
                }),
                ..surface()
            };
        })
    }

    /// Returns the same map with shapes that only reflect the sun in every other quarter around them.
    pub fn shiny(self) -> Self {
        self.with(|ready| {
            let mask = |[x, _]: [u32; 2]| [if x < 8 { 255 } else { 0 }; 4];
            ready
                .images
                .push(picture(16, lycan_map::Content::Numbers, mask));
            // Textures only repeat with one that has colors.
            ready.images.push(pixel([255; 4]));
            ready.materials[0].texture = Some(1);
            ready.materials[0].roughness = 0.5;
            ready.materials[0].shine = Some(lycan_map::Shine {
                mask: Some(0),
                repeats: 2.0,
                strength: 6.0,
                power: 2.0,
            });
        })
    }

    /// Returns the same map with a face around its only shape, and red lenses around that.
    ///
    /// Around its middle, the 10th of 16 columns has the white of an eye, the 11th a blue iris, and the 12th one that is hidden.
    /// The 13th has a red cheek that covers half of the skin, the 14th an orange mouth, and the 15th a green eyebrow.
    pub fn face(self, has_lenses: bool) -> Self {
        self.with(|ready| {
            let sheet = ready.images.len();
            ready.images.push(faces());
            let face = drawn(sheet);
            let lens = lycan_map::Material {
                color: [1.0, 0.0, 0.0, 0.4],
                casts_shadow: false,
                ..surface()
            };
            let around = [(face, 1.02), (lens, 1.04)];
            for (material, size) in around.into_iter().take(1 + usize::from(has_lenses)) {
                let mut copy = ready.copies[0].clone();
                copy.shape = ready.shapes.len();
                copy.place.scale *= size;
                // The middle of the lenses is before that of the face.
                copy.place.translation.y -= (size - 1.0) * copy.place.scale.y * 0.25;
                ready.copies.push(copy);
                ready.shapes.push(ball(ready.materials.len()));
                ready.materials.push(material);
            }
        })
    }

    /// Returns the same map with clear glass 4 meters south of its middle.
    pub fn behind_glass(self, roughness: f32) -> Self {
        self.with(|ready| {
            let mut copy = ready.copies[0].clone();
            copy.shape = ready.shapes.len();
            copy.place.translation = vec3(0.0, -4.0, 0.0) / METERS;
            copy.place.scale = vec3(20.0, 0.1, 20.0) / METERS;
            ready.copies.push(copy);
            ready.shapes.push(ball(ready.materials.len()));
            ready.materials.push(lycan_map::Material {
                roughness,
                kind: lycan_map::Kind::Glass(lycan_map::Glass {
                    absorption: 0.0,
                    blur: 1.0,
                    refraction: 1.0,
                }),
                ..surface()
            });
        })
    }

    /// Returns the same map with shapes that are plants, which get this color in the wind.
    pub fn windy(self, color: [f32; 3]) -> Self {
        self.with(|ready| {
            ready.images.push(pixel([255; 4]));
            ready.materials[0].kind = plant(color, 0, 0.0);
        })
    }

    /// Returns the same map with a dandelion at a place in meters, which is also there before it is drawn.
    pub fn with_dandelion(mut self, place: Vec3) -> Self {
        let place = vec3(place.x, -place.z, place.y) / METERS;
        self.dandelions.push(Affine3A::from_translation(place));
        self.with(|ready| ready.dandelions.push(Affine3A::from_translation(place)))
    }

    /// Returns the same map with a shopkeeper, who is also there before the map is drawn.
    pub fn with_keeper(mut self, keeper: Keeper) -> Self {
        self.keepers.push(keeper);
        self.with(|ready| ready.keepers.push(keeper))
    }

    /// Returns the same map with water everywhere at a height in meters, which is only known and not drawn.
    pub fn with_water(mut self, height: f32) -> Self {
        let mut heights = Heights::new(Vec3::splat(-400.0), Vec3::splat(400.0));
        // One corner is far enough outside to cover the whole square, in the cells of the heights.
        let corners = [vec2(-1.0, -1.0), vec2(1e5, -1.0), vec2(-1.0, 1e5)];
        heights.fill(corners.map(|corner| corner.extend(height / METERS)), true);
        self.heights = Some(heights);
        self
    }

    /// Returns the same map with balls of fur, which the wind moves by so many meters at their top.
    pub fn furry(self, push: f32) -> Self {
        self.with(|ready| {
            let mut ball = ball(0);
            for (mesh, _) in &mut ball.forms {
                let places = mesh.attribute(Mesh::ATTRIBUTE_POSITION);
                let places = places.and_then(VertexAttributeValues::as_float3);
                let heights = places
                    .unwrap_or_default()
                    .iter()
                    .map(|place| place[2] + 0.5);
                let colors: Vec<_> = heights.map(|height| [height, 0.0, 0.0, 1.0]).collect();
                mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
            }
            ready.shapes[0] = ball;
            ready.images.push(pixel([255; 4]));
            ready.materials[0].texture = Some(0);
            ready.materials[0].kind = lycan_map::Kind::Fur(lycan_map::Fur {
                noise: 0,
                repeats: 1.0,
                darkness: 0.0,
                rim: [0.0; 3],
                rim_power: 1.0,
                rim_width: 1.0,
                shortest: 1.0,
                is_curved: false,
                bumps: None,
                breeze: Some(lycan_map::Breeze {
                    noise: 0,
                    push: push / METERS,
                    repeats: 1.0,
                    pace: 1.0,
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

/// Returns a bone at a place in meters, seen from its parent.
fn bone(name: &str, parent: Option<usize>, place: Vec3) -> Bone {
    Bone {
        name: name.to_owned(),
        parent,
        place: place / METERS,
        turn: Quat::IDENTITY,
    }
}

/// Returns the corners and triangles of a cube of half a meter with this middle.
fn block(middle: Vec3) -> (Corners, Vec<u32>) {
    let middle = middle / METERS;
    let sides = [
        Vec3::X,
        Vec3::Y,
        Vec3::Z,
        Vec3::NEG_X,
        Vec3::NEG_Y,
        Vec3::NEG_Z,
    ];
    let mut corners = Corners::default();
    let mut indices = Vec::new();
    for normal in sides {
        let right = normal.any_orthonormal_vector();
        let up = normal.cross(right);
        let first = corners.positions.len() as u32;
        for [x, y] in [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]] {
            let corner = normal + right * x + up * y;
            corners.positions.push(middle + corner * 0.25 / METERS);
            corners.normals.push(normal);
            corners.uvs.push(Vec2::ZERO);
        }
        indices.extend([0, 1, 2, 0, 2, 3].map(|corner| first + corner));
    }
    (corners, indices)
}

/// Returns something to hold that is a cube with this middle.
fn held(name: &str, middle: Vec3) -> Thing {
    let (corners, indices) = block(middle);
    Thing::new(name, vec![lycan_map::Mesh::new(corners, indices)])
}

/// Returns a cube that follows a bone, whose middle is at that bone but elsewhere in the mesh.
fn cube(bone: usize, middle: Vec3) -> Skinned {
    let (mut corners, indices) = block(middle);
    let count = corners.positions.len();
    corners.bones = vec![[0; 4]; count];
    corners.weights = vec![[1.0, 0.0, 0.0, 0.0]; count];
    Skinned {
        binds: vec![Bind {
            bone,
            from_mesh: Affine3A::from_translation(-middle / METERS),
        }],
        parts: vec![lycan_map::Mesh::new(corners, indices)],
    }
}

/// Returns the material of a face whose pictures are on this sheet.
fn drawn(sheet: usize) -> lycan_map::Material {
    let [eyes, eye_mask, irises, extra, mouth, eyebrows] = FACE.map(|tile| {
        let corner = [tile % 4, tile / 4].map(|at| at as f32 / 4.0);
        lycan_map::Tile {
            sheet,
            corner,
            size: [0.25; 2],
        }
    });
    lycan_map::Material {
        casts_shadow: false,
        kind: lycan_map::Kind::Face(Box::new(lycan_map::Face {
            pictures: lycan_map::Pictures {
                eyes,
                eye_mask,
                irises,
                extra,
                mouth,
                eyebrows,
            },
            iris_color: [0.0, 0.0, 1.0],
            eyebrow_color: [0.0, 1.0, 0.0],
            extra_color: [1.0, 0.0, 0.0],
            extra_weight: 999.0,
            threshold: 0.5,
            smoothness: 1.0,
        })),
        ..surface()
    }
}

impl Costumes {
    /// Returns a body that only has a face, and can wear `top=sleeve` like the other one.
    ///
    /// Its only picture is still missing.
    #[cfg(test)]
    pub(super) fn faced() -> Self {
        let body = vec![bone("arm", None, Vec3::ZERO)];
        let body = Piece::new("", "", body, vec![cube(0, Vec3::ZERO)]);
        let bones = vec![bone("arm", None, Vec3::ZERO)];
        let sleeve = Piece::new("top", "sleeve", bones, vec![cube(0, Vec3::X)]);
        let wardrobe = Wardrobe::new(vec![(body, vec![drawn(0)]), (sleeve, vec![surface()])]);
        Costumes::new(wardrobe)
    }

    /// Returns a body with a red hand 1.5 m to the east of its shoulder, which is 2 m high.
    ///
    /// It moves with [`Animations::sample`], which can turn its hand.
    /// The outfit `top=sleeve` has a blue sleeve between both, on a bone of its own.
    /// Its `upgrades.rod_1` is green and 1 m above the hand that holds it, or 3 m to the west of that on the back.
    /// Its `upgrades.bobber_1` is red and 1 m above the rod while nobody fishes.
    /// Its `fish_22` is yellow with blue edges if it shines, with a length of 10 to 30 cm, and 1 m to the south of the hand.
    /// Its dandelions are blue and 1 m to the north of where they grow.
    /// All of its pictures for effects are white, and only that for rings is red.
    pub fn sample() -> Self {
        let body = vec![
            bone("root", None, Vec3::ZERO),
            bone("arm", Some(0), Vec3::Z * 2.0),
            bone("hand", Some(1), Vec3::X * 1.5),
        ];
        let hand = cube(2, vec3(1.5, 0.0, 2.0));
        // Its arm is somewhere else, but the one of the body counts.
        let bones = vec![
            bone("arm", None, Vec3::splat(9.0)),
            bone("cuff", Some(0), Vec3::X * 0.75),
        ];
        let sleeve = cube(1, Vec3::X * 5.0);
        let mut sleeve = Piece::new("top", "sleeve", bones, vec![sleeve]);
        sleeve.swings.push(Swing {
            bone: 1,
            start: Vec3::ZERO,
            end: Vec3::X,
            haste: 16.0,
            stiffness: 1.0,
            damping: 1.0,
            radius: 1.0,
            mass: 1.0,
            gravity: 0.0,
            calm: 0.0,
            lean: None,
        });
        let colored = |[red, green, blue]: [f32; 3]| lycan_map::Material {
            color: [red, green, blue, 1.0],
            ..surface()
        };
        let mut wardrobe = Wardrobe::new(vec![
            (
                Piece::new("", "", body, vec![hand]),
                vec![colored([1.0, 0.0, 0.0])],
            ),
            (sleeve, vec![colored([0.0, 0.0, 1.0])]),
        ]);
        let body = &wardrobe.pieces[0].bones;
        wardrobe.animations = Some(Animations::sample(body));
        wardrobe.attachments = vec![bone("hold", Some(2), Vec3::X)];
        let rod = held("upgrades.rod_1", Vec3::Z);
        wardrobe.add(rod, vec![colored([0.0, 1.0, 0.0])]);
        wardrobe.grip = Some(Grip {
            hand: 2,
            fish: 2,
            back: 0,
            stowed: Affine3A::from_translation(Vec3::X * -4.0 / METERS),
            launcher: Affine3A::from_translation(Vec3::Y * 0.5 / METERS),
            bobber: Affine3A::from_translation(Vec3::Z * 2.0 / METERS),
        });
        let bobber = held("upgrades.bobber_1", Vec3::ZERO);
        wardrobe.add(bobber, vec![colored([1.0, 0.0, 0.0])]);
        let dandelion = held(Thing::DANDELION, Vec3::Y);
        wardrobe.add(dandelion, vec![colored([0.0, 0.0, 1.0])]);
        let mut fish = held("fish_22", Vec3::ZERO);
        let hold = Hold {
            outside: Affine3A::from_translation(Vec3::NEG_Y / METERS),
            inside: Affine3A::IDENTITY,
        };
        fish.catch = Some(Catch {
            range: [10.0, 30.0],
            space: [Vec3::splat(-0.25 / METERS), Vec3::splat(0.25 / METERS)],
            is_large: false,
            caught: hold,
            small: hold,
            large: hold,
        });
        let white = texture(1, lycan_map::Content::Colors, |_| [255; 4]);
        let red = texture(1, lycan_map::Content::Colors, |_| [255, 0, 0, 255]);
        let noise = texture(4, lycan_map::Content::Numbers, |[x, y]| {
            [((y * 4 + x) * 7 % 16 * 17) as u8; 4]
        });
        wardrobe.textures.extend([white, red, noise]);
        let sprites = lycan_map::Sprite::ALL.map(|sprite| match sprite {
            lycan_map::Sprite::Ripple => 1,
            lycan_map::Sprite::Noise => 2,
            _ => 0,
        });
        wardrobe.sprites = sprites.map(Some).to_vec();
        wardrobe.add(fish, vec![scales()]);
        wardrobe.ragdoll = Ragdoll {
            limbs: [1, 2].map(limb).to_vec(),
            joints: vec![Joint {
                limbs: [0, 1],
                places: [Vec3::X * 1.5 / METERS, Vec3::ZERO],
                turns: [Quat::IDENTITY; 2],
                swing: Some(1.0),
                twist: None,
                drive: Drive::Friction(0.5),
                collides: false,
                break_force: None,
                break_torque: None,
            }],
        };
        Costumes::new(wardrobe)
    }
}

/// Returns the material of a yellow fish, whose edges are blue if it shines.
fn scales() -> lycan_map::Material {
    lycan_map::Material {
        kind: lycan_map::Kind::Fish(lycan_map::Fish {
            ambience: 0.0,
            glow: None,
            glow_strength: 0.0,
            shimmer: Some(lycan_map::Shimmer {
                colors: 0,
                noise: 0,
                waves: [0.0; 4],
                edges: [1.0, 0.0, 1.0, -1.0],
                strength: [0.0; 2],
                rim: [0.0, 0.0, 1.0],
                rim_shape: [1.0, 5.0],
            }),
            bend: lycan_map::Bend::default(),
        }),
        color: [1.0, 1.0, 0.0, 1.0],
        ..surface()
    }
}

/// Returns a limb on a bone whose capsule is as long as the number of that bone.
fn limb(bone: usize) -> Limb {
    Limb {
        bone,
        body: Body {
            colliders: vec![Collider {
                solid: Solid::Capsule {
                    ends: [Vec3::ZERO, Vec3::X * bone as f32],
                    radius: 1.0,
                },
                surface: default(),
            }],
            mass: None,
            mass_center: None,
            linear_damping: 0.0,
            angular_damping: 0.0,
            inertia: 1.0,
            gravity: 1.0,
        },
    }
}
