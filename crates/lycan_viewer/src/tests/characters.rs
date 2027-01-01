//! Checks that skin, faces and clothes look like in the game.

use std::sync::Arc;
use std::time::Duration;
use std::{env, fs};

use bevy::asset::RenderAssetUsages;
use bevy::ecs::system::RunSystemOnce;
use bevy::image::{CompressedImageFormats, ImageSampler, ImageType};
use bevy::mesh::MeshTag;
use bevy::mesh::morph::MorphWeights;
use bevy::pbr::ViewLightEntities;
use bevy::prelude::*;
use bevy::render::RenderApp;
use lycan_map::{Bind, Bone, Corners, Kind, Light, Mesh, Piece, Skinned, Species, Wardrobe, Wings};
use lycan_recording::motion::{Motion, Setting};
use lycan_recording::{METERS, MapId, PlayerId, UnixTime};
use lycan_render::{Backdrop, Cast, Character, Costumes, Land, Rig, Skeleton};

use super::{
    color_at, difference, draw, largest_difference, open_with_someone_at, put_camera, run_until,
    take_last_picture, take_picture,
};
use crate::figures::fireworks::Launcher;
use crate::figures::{Figure, Heads};
use crate::people::Chosen;
use crate::picture::TakePicture;
use crate::playback::Playback;
use crate::recording::Opened;
use crate::recording::live::samples::live;
use crate::recording::{Outfits, Who};
use crate::settings::{PictureSize, Settings, Viewpoint};
use crate::stage::Stage;
use crate::status::Status;
use crate::view::View;

/// Returns the light of the pond in the game, but with other colors and from this direction.
fn light(sun: [f32; 3]) -> Light {
    Light {
        sun: Some(sun.into()),
        sun_color: [1.5, 0.7, 0.6],
        sky_color: [0.2, 0.25, 0.3],
        exposure: 1.319_508,
        brightness: 1.185,
        saturation: 1.04,
        exemption: 0.523,
        exposure_exemption: 0.942_148_75,
    }
}

/// Returns the colors of a ball that is seen from the south, in these directions from its middle.
fn colors_of(land: Land, directions: &[Vec3]) -> Vec<Srgba> {
    colors_with_gaze(land, directions, Vec2::ZERO)
}

/// Returns the same for a face whose eyes look to the side and up by these shares.
fn colors_with_gaze(land: Land, directions: &[Vec3], gaze: Vec2) -> Vec<Srgba> {
    let mut stage = open_with_someone_at(vec3(0.0, 0.0, 200.0));
    let world = stage.world();
    world.insert_resource(land);
    put_camera(world, Transform::from_xyz(0.0, 0.0, 8.0));
    if gaze != Vec2::ZERO {
        draw(&mut stage, 5);
        let world = stage.world();
        let mut parts = world.query_filtered::<Entity, With<Mesh3d>>();
        let parts: Vec<Entity> = parts.iter(world).collect();
        let [x, y] = gaze.to_array().map(|place| (place * 32767.0) as i16 as u16);
        for part in parts {
            let tag = u32::from(x) | u32::from(y) << 16;
            world.entity_mut(part).insert(MeshTag::new(tag));
        }
    }
    let picture = take_last_picture(&mut stage);
    let world = stage.world();
    let mut view = world.query_filtered::<(&Camera, &GlobalTransform), With<View>>();
    let (camera, transform) = view.single(world).unwrap();
    let color = |direction: &Vec3| {
        let place = direction.normalize() * 2.0;
        let pixel = camera.world_to_viewport(transform, place).unwrap();
        color_at(&picture, pixel.as_uvec2())
    };
    directions.iter().map(color).collect()
}

fn ball() -> Land {
    Land::of(&[(Vec3::ZERO, Vec3::splat(4.0), false)])
}

#[test]
#[ignore = "needs a graphics card"]
fn skin_has_two_shades_and_ears_have_more() {
    // These colors are what the shaders of the game make of this light.
    let expected = [
        (vec3(0.6, 0.35, 0.7), [192, 162, 150]),
        (vec3(0.2, 0.6, 0.77), [191, 161, 149]),
        (vec3(-0.7, 0.3, 0.65), [132, 123, 124]),
        (vec3(-0.3, 0.2, 0.93), [132, 123, 124]),
        (vec3(0.8, -0.2, 0.57), [197, 90, 158]),
        (vec3(0.4, -0.25, 0.88), [161, 71, 140]),
        (vec3(-0.6, -0.4, 0.7), [90, 47, 117]),
    ];
    let land = ball().lit(light([0.8, 0.0, 0.6]), [1.0; 3]).tanned(false);
    let colors = colors_of(land, &expected.map(|(direction, _)| direction));
    for (color, (direction, expected)) in colors.into_iter().zip(expected) {
        let color = color.to_u8_array_no_alpha();
        let mut pairs = color.iter().zip(expected);
        let is_same = pairs.all(|(one, other)| one.abs_diff(other) <= 3);
        assert!(is_same, "{color:?} is not {expected:?} at {direction}");
    }
}

#[test]
#[ignore = "needs a graphics card"]
fn clothes_hide_the_skin_below_them() {
    let places = [vec3(0.6, 0.35, 0.7), vec3(0.6, -0.35, 0.7)];
    let shoot = |is_dressed| {
        let land = ball().lit(light([0.8, 0.0, 0.6]), [1.0; 3]);
        colors_of(land.tanned(is_dressed), &places)
    };
    let [bare, dressed] = [false, true].map(shoot);
    assert!(difference(bare[0], dressed[0]) > 0.2, "skin is still there");
    assert!(difference(bare[1], dressed[1]) < 0.02, "the ear is gone");
}

#[test]
#[ignore = "needs a graphics card"]
fn faces_have_their_pictures_in_order_and_lenses_only_tint_the_skin() {
    // Each is in the middle of one of the columns that the sample describes.
    let places = [9, 10, 11, 12, 13, 14].map(|column| {
        let (north, east) = ((column as f32 + 0.5) / 16.0 * std::f32::consts::TAU).sin_cos();
        vec3(east, 0.0, -north)
    });
    let places = [&places[..], &[vec3(0.0, 0.8, 0.6)]].concat();
    let shoot = |has_lenses| {
        let land = ball().lit(light([0.0, -0.8, 0.6]), [0.0; 3]);
        colors_of(land.face(has_lenses), &places)
    };
    let [bare, behind] = [false, true].map(shoot);
    let [eye, iris, hidden, cheek, mouth, eyebrow, skin] = bare[..] else {
        panic!("a color is missing");
    };
    let least = |color: Srgba| color.red.min(color.green).min(color.blue);
    assert!(least(eye) > 0.6, "the eye is {eye:?}");
    assert!(
        difference(eye, hidden) < 0.05,
        "the iris shows as {hidden:?}"
    );
    assert!(iris.blue > iris.red + 0.3, "the iris is {iris:?}");
    assert!(cheek.red > cheek.green + 0.2, "the cheek is {cheek:?}");
    assert!(cheek.red < mouth.red - 0.05, "the cheek covers everything");
    assert!(mouth.red > mouth.green + 0.1, "the mouth is {mouth:?}");
    assert!(mouth.green > mouth.blue + 0.1, "the mouth is {mouth:?}");
    assert!(eyebrow.green > eyebrow.red + 0.3, "the brow is {eyebrow:?}");
    let is_tinted = difference(behind[6], skin) > 0.1;
    assert!(is_tinted, "no lens is before the skin");
    for (behind, bare) in behind.iter().zip([eye, iris, hidden]) {
        assert!(difference(*behind, bare) < 0.02, "{bare:?} is {behind:?}");
    }
}

#[test]
#[ignore = "needs a graphics card"]
fn an_iris_moves_inside_of_its_half() {
    // The mask lets the iris show in these two columns, but it only is in the second one.
    let places = [9, 10].map(|column| {
        let (north, east) = ((column as f32 + 0.5) / 16.0 * std::f32::consts::TAU).sin_cos();
        vec3(east, 0.0, -north)
    });
    let is_blue = |gaze| {
        let land = ball().lit(light([0.0, -0.8, 0.6]), [0.0; 3]);
        let colors = colors_with_gaze(land.face(false), &places, vec2(gaze, 0.0));
        colors
            .iter()
            .map(|color| color.blue > color.red + 0.3)
            .collect::<Vec<_>>()
    };
    assert_eq!(is_blue(0.0), [false, true]);
    assert_eq!(is_blue(0.125), [true, true]);
    assert_eq!(is_blue(-0.125), [false, false]);
    assert_eq!(is_blue(0.9), [false, false], "it left its half");
}

#[test]
#[ignore = "needs a graphics card"]
fn clothes_only_shine_where_their_mask_is_white() {
    let land = ball().lit(light([0.0, -0.8, 0.6]), [0.0; 3]).shiny();
    let colors = colors_of(land, &[vec3(-0.2, 0.33, 0.95), vec3(0.2, 0.33, 0.95)]);
    let [white, black] = colors[..] else {
        panic!("a color is missing");
    };
    assert!(white.red > black.red + 0.02, "{white:?} is like {black:?}");
}

#[test]
#[ignore = "needs a graphics card"]
fn only_the_copies_of_wings_near_them_can_be_seen() {
    // The wing always is where its first copy is, to the west, and the other copy is to the east.
    let corners = |side: f32, copy| {
        let places = [[0.0, -1.0], [side, -1.0], [side, 1.0], [0.0, 1.0]];
        places.map(|[x, y]| (vec3(x, y, 0.0), vec4(copy, 0.0, 0.0, 1.0)))
    };
    let corners = [corners(-1.0, 0.0), corners(1.0, 0.5)].concat();
    let mesh = Mesh::new(
        Corners {
            positions: corners.iter().map(|(place, _)| *place / METERS).collect(),
            normals: vec![Vec3::Z; 8],
            uvs: vec![Vec2::ZERO; 8],
            colors: corners.iter().map(|(_, color)| *color).collect(),
            ..default()
        },
        vec![0, 2, 1, 0, 3, 2, 4, 5, 6, 4, 6, 7],
    );
    // No bone moves them, because they only follow the whole body.
    let skin = Skinned {
        binds: Vec::new(),
        parts: vec![mesh],
    };
    let material = lycan_map::Material {
        kind: Kind::Wings(Wings {
            speed: 0.0,
            trail: 0.4,
            strength: 1.0,
        }),
        ..default()
    };
    let body = Piece::new("", "", Vec::new(), vec![skin]);
    let mut wardrobe = Wardrobe::new(vec![(body, vec![material])]);
    wardrobe.species = Species::Bee;
    let mut stage = open_with_someone_at(vec3(0.0, 0.0, 200.0));
    let world = stage.world();
    let ground = (Vec3::NEG_Y, vec3(20.0, 0.1, 20.0), false);
    world.insert_resource(Land::of(&[ground]).lit(super::light(), [0.5; 3]));
    let costumes = Costumes::new(wardrobe);
    world.resource_mut::<Cast>().show(costumes);
    world.spawn(Character {
        species: Species::Bee,
        ..default()
    });
    let above = Transform::from_xyz(0.0, 8.0, 0.0).looking_to(Vec3::NEG_Y, Vec3::NEG_Z);
    put_camera(world, above);
    let picture = take_last_picture(&mut stage);
    let world = stage.world();
    let mut view = world.query_filtered::<(&Camera, &GlobalTransform), With<View>>();
    let (camera, transform) = view.single(world).unwrap();
    let [near, far, ground] = [-0.5, 0.5, 1.5].map(|east| {
        let pixel = camera.world_to_viewport(transform, Vec3::X * east);
        color_at(&picture, pixel.unwrap().as_uvec2())
    });
    assert!(difference(near, ground) > 0.1, "no wing is at {near:?}");
    assert!(difference(far, ground) < 0.02, "a copy shows as {far:?}");
}

#[test]
#[ignore = "needs a graphics card"]
fn a_morph_also_changes_the_shadow() {
    // The body is a square above the ground, which a morph moves to the east.
    let corners = [[-0.5, -0.5], [0.5, -0.5], [0.5, 0.5], [-0.5, 0.5]];
    let mesh = Mesh::new(
        Corners {
            positions: corners.map(|[x, y]| vec3(x, y, 1.0) / METERS).into(),
            normals: vec![Vec3::Z; 4],
            uvs: vec![Vec2::ZERO; 4],
            bones: vec![[0; 4]; 4],
            weights: vec![[1.0, 0.0, 0.0, 0.0]; 4],
            morphs: vec![vec![[Vec3::X * 1.5 / METERS, Vec3::ZERO]; 4]],
            ..default()
        },
        vec![0, 1, 2, 0, 2, 3],
    );
    let bone = Bone {
        name: "root".to_owned(),
        parent: None,
        place: Vec3::ZERO,
        turn: Quat::IDENTITY,
    };
    let bind = Bind {
        bone: 0,
        from_mesh: default(),
    };
    let skin = Skinned {
        binds: vec![bind],
        parts: vec![mesh],
    };
    let body = Piece::new("", "", vec![bone], vec![skin]);
    let mut wardrobe = Wardrobe::new(vec![(body, vec![default()])]);
    wardrobe.morphs = vec!["away".to_owned()];
    let mut stage = open_with_someone_at(vec3(0.0, 0.0, 200.0));
    let world = stage.world();
    let ground = (Vec3::NEG_Y * 0.05, vec3(20.0, 0.1, 20.0), false);
    world.insert_resource(Land::of(&[ground]).lit(super::light(), [0.5; 3]));
    let costumes = Costumes::new(wardrobe);
    world.resource_mut::<Cast>().show(costumes);
    let someone = world.spawn(Character::default()).id();
    let above = Transform::from_xyz(0.0, 8.0, 0.0).looking_to(Vec3::NEG_Y, Vec3::NEG_Z);
    put_camera(world, above);
    // The sun is in the east, so each shadow is to the west of the square.
    for share in [0.0, 1.0, 0.0] {
        if let Some(mut weights) = stage.world().get_mut::<MorphWeights>(someone) {
            weights.weights_mut()[0] = share;
        }
        let picture = take_last_picture(&mut stage);
        let world = stage.world();
        let mut view = world.query_filtered::<(&Camera, &GlobalTransform), With<View>>();
        let (camera, transform) = view.single(world).unwrap();
        let [west, east] = [-1.0, 0.65].map(|east| {
            let pixel = camera.world_to_viewport(transform, Vec3::X * east);
            color_at(&picture, pixel.unwrap().as_uvec2()).red
        });
        assert!(west != east, "there is no shadow with {share}");
        assert_eq!(west > east, share > 0.5, "{west} and {east} with {share}");
    }
}

#[test]
#[ignore = "needs a graphics card"]
fn a_turned_arm_moves_the_hand_the_sleeve_and_the_shadow() {
    let ground = (Vec3::ZERO, vec3(20.0, 0.1, 20.0), false);
    let mut stage = open_with_someone_at(vec3(0.0, 0.0, 200.0));
    let world = stage.world();
    world.insert_resource(Land::of(&[ground]).lit(super::light(), [0.5; 3]));
    let costumes = Costumes::sample();
    world.resource_mut::<Cast>().show(costumes);
    let outfit = "top=sleeve".to_owned();
    let someone = world
        .spawn(Character {
            outfit,
            ..default()
        })
        .id();
    let mut shoot = |change: &dyn Fn(&mut World), eye: Vec3, places: &[Vec3]| {
        let world = stage.world();
        change(world);
        put_camera(
            world,
            Transform::from_translation(eye).looking_to(Vec3::NEG_Y, Vec3::NEG_Z),
        );
        let picture = take_last_picture(&mut stage);
        let world = stage.world();
        let mut view = world.query_filtered::<(&Camera, &GlobalTransform), With<View>>();
        let (camera, transform) = view.single(world).unwrap();
        let pixels = places
            .iter()
            .map(|place| camera.world_to_viewport(transform, *place).unwrap());
        let colors = pixels.map(|pixel| color_at(&picture, pixel.as_uvec2()));
        colors.collect::<Vec<_>>()
    };
    // These are on top of the hand and the sleeve, in the shadow of the hand, and on empty ground.
    let east = [
        vec3(1.5, 2.25, 0.0),
        vec3(0.75, 2.25, 0.0),
        vec3(-0.26, 0.05, 0.0),
    ];
    let north = [
        vec3(0.0, 2.25, -1.5),
        vec3(0.0, 2.25, -0.75),
        vec3(-1.76, 0.05, -1.5),
    ];
    let empty = vec3(-3.0, 0.05, 2.0);
    let check = |colors: &[Srgba], has_hand: bool, has_sleeve: bool| {
        let [hand, sleeve, shadow, ground] = colors[..] else {
            panic!("a color is missing");
        };
        assert_eq!(hand.red > hand.green + 0.3, has_hand, "{colors:?}");
        assert_eq!(sleeve.blue > sleeve.green + 0.3, has_sleeve, "{colors:?}");
        assert_eq!(shadow.green < ground.green - 0.1, has_hand, "{colors:?}");
    };
    let eye = Vec3::Y * 8.0;
    let [at_east, at_north] = [east, north].map(|places| [&places[..], &[empty]].concat());
    check(&shoot(&|_| {}, eye, &at_east), true, true);
    let turn = |world: &mut World| {
        // The people of the recording are characters too.
        let mut bodies = world.query::<(&Transform, &mut Skeleton)>();
        for (stand, mut body) in bodies.iter_mut(world) {
            let mut pose = [0, 1].map(|bone| body.place(bone).unwrap());
            pose[1].turn = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
            body.pose(&pose);
            body.settle(stand);
        }
    };
    check(&shoot(&turn, eye, &at_north), true, true);
    check(&shoot(&|_| {}, eye, &at_east), false, false);
    // Nothing of the mesh is here without the turned bone.
    let near = shoot(&|_| {}, vec3(0.0, 3.6, -1.5), &north[..1]);
    assert!(near[0].red > near[0].green + 0.3, "the hand vanished");

    let undress = |world: &mut World| {
        world.get_mut::<Character>(someone).unwrap().outfit.clear();
    };
    check(&shoot(&undress, eye, &at_north), true, false);
    let leave = |world: &mut World| {
        world.despawn(someone);
    };
    check(&shoot(&leave, eye, &at_north), false, false);
}

#[test]
#[ignore = "needs a graphics card"]
fn walls_hide_characters_who_are_in_saved_pictures() {
    let wall = (Vec3::Z * 3.0, vec3(20.0, 20.0, 0.5), false);
    let mut stage = open_with_someone_at(vec3(0.0, 0.0, 200.0));
    let world = stage.world();
    world.insert_resource(Land::of(&[wall]).lit(super::light(), [0.5; 3]));
    let costumes = Costumes::sample();
    world.resource_mut::<Cast>().show(costumes);
    let someone = world.spawn(Character::default()).id();
    put_camera(world, Transform::from_xyz(1.5, 2.0, 8.0));
    let red = |picture: &Image| {
        let color = color_at(picture, picture.size() / 2);
        color.red - color.green
    };
    let behind = red(&take_last_picture(&mut stage));
    assert!(behind < 0.02, "the hand shines through the wall, {behind}");
    let mut place = stage.world().get_mut::<Transform>(someone).unwrap();
    place.translation.z = 4.0;
    let before_wall = red(&take_last_picture(&mut stage));
    assert!(before_wall > 0.3, "the hand is not there, {before_wall}");

    // Pictures go to the folder in which the program runs.
    let folder = env::temp_dir().join(format!("lycan-picture-{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();
    let before = env::current_dir().unwrap();
    env::set_current_dir(&folder).unwrap();
    stage.world().write_message(TakePicture(PictureSize::View));
    run_until(&mut stage, |world| {
        matches!(world.resource::<Status>(), Status::Saved(_))
    });
    let Status::Saved(path) = stage.world().resource::<Status>() else {
        panic!("the picture is gone");
    };
    let bytes = fs::read(path).unwrap();
    env::set_current_dir(before).unwrap();
    fs::remove_dir_all(&folder).unwrap();
    let saved = Image::from_buffer(
        &bytes,
        ImageType::Extension("png"),
        CompressedImageFormats::NONE,
        true,
        ImageSampler::Default,
        RenderAssetUsages::all(),
    );
    let saved = red(&saved.unwrap());
    assert!(
        (saved - before_wall).abs() < 0.05,
        "{saved} is not {before_wall}"
    );

    stage.world().resource_mut::<Settings>().has_map = false;
    let bare = red(&take_last_picture(&mut stage));
    assert!(bare > 0.3, "the hand is gone without the map, {bare}");
    stage.world().despawn(someone);
    let empty = red(&take_last_picture(&mut stage));
    assert!(empty < 0.05, "the hand stays, {empty}");
}

#[test]
#[ignore = "needs a graphics card"]
fn fog_follows_people_who_walk_while_the_view_rests() {
    let wall = (Vec3::Z * -6.0, vec3(60.0, 60.0, 0.5), false);
    let mut stage = open_with_someone_at(Vec3::ZERO);
    let world = stage.world();
    world.insert_resource(Land::of(&[wall]).lit(super::light(), [0.5; 3]));
    world.resource_mut::<Settings>().has_people = false;
    let costumes = Costumes::sample();
    world.resource_mut::<Cast>().show(costumes);
    let someone = world.spawn(Character::default()).id();
    let mut shoot = |from: f32, to: f32| {
        // The fog only starts anew with the camera, and remembers where everyone was then.
        let [_, _, picture] = [(from, 8.0), (from, 9.0), (to, 9.0)].map(|(z, eye)| {
            // Their hand is in the middle of the picture, as the fog is.
            let place = Transform::from_xyz(-1.5, -1.7, z);
            stage.world().entity_mut(someone).insert(place);
            put_camera(stage.world(), Transform::from_xyz(0.0, 0.3, eye));
            take_last_picture(&mut stage)
        });
        picture
    };
    let [behind, before, away] = [-4.0, 4.0, 100.0];
    let left = largest_difference(&shoot(before, away), &shoot(away, away));
    assert!(left < 0.05, "someone who left changes a pixel by {left}");

    // The hand is in the middle of the picture.
    let mut hand = |from, to| {
        let picture = shoot(from, to);
        color_at(&picture, picture.size() / 2)
    };
    let [bare, foggy] = [before, behind].map(|z| hand(z, z));
    let fog = difference(bare, foggy);
    assert!(fog > 0.2, "the fog only changes the hand by {fog}");
    let came = difference(hand(behind, before), bare);
    assert!(came < 0.02, "fog is {came} off after coming closer");
    let went = difference(hand(before, behind), foggy);
    assert!(went < 0.02, "fog is {went} off after going away");
}

#[test]
#[ignore = "needs a graphics card"]
fn shadows_follow_people_who_walk_but_voxels_stay() {
    let ground = (Vec3::ZERO, vec3(20.0, 0.1, 20.0), false);
    let mut stage = open_with_someone_at(vec3(0.0, 0.0, 200.0));
    let world = stage.world();
    world.insert_resource(Land::of(&[ground]).lit(super::light(), [0.5; 3]));
    let costumes = Costumes::sample();
    world.resource_mut::<Cast>().show(costumes);
    let someone = world.spawn(Character::default()).id();
    let eye = Transform::from_xyz(0.0, 8.0, 0.0);
    put_camera(world, eye.looking_to(Vec3::NEG_Y, Vec3::NEG_Z));
    draw(&mut stage, 60);
    let version = |world: &mut World| {
        let mut views = world.query::<&Backdrop>();
        views.single(world).unwrap().version()
    };
    let before = version(stage.world());
    let mut drawn = 0;
    for step in 1..=30 {
        let mut place = stage.world().get_mut::<Transform>(someone).unwrap();
        place.translation.x = step as f32 * 0.1;
        draw(&mut stage, 1);
        let render = stage.app().sub_app_mut(RenderApp).world_mut();
        let mut views = render.query::<&ViewLightEntities>();
        drawn += views
            .iter(render)
            .map(|view| view.lights.len())
            .sum::<usize>();
    }
    assert_eq!(version(stage.world()), before);
    // Pixels of the last of three parts are so large that it does not need every step.
    let is_enough = (60..90).contains(&drawn);
    assert!(is_enough, "parts of the shadows are drawn {drawn} times");
    // Nobody moves any more, so they stay.
    draw(&mut stage, 5);
    let render = stage.app().sub_app_mut(RenderApp).world_mut();
    let mut views = render.query::<&ViewLightEntities>();
    assert!(views.iter(render).all(|view| view.lights.is_empty()));

    let shadows = |picture: &Image, world: &mut World| {
        let mut view = world.query_filtered::<(&Camera, &GlobalTransform), With<View>>();
        let (camera, transform) = view.single(world).unwrap();
        let places = [
            vec3(-3.0, 0.05, 2.0),
            vec3(-0.26, 0.05, 0.0),
            vec3(2.74, 0.05, 0.0),
        ];
        let [ground, old, new] = places
            .map(|place| camera.world_to_viewport(transform, place).unwrap())
            .map(|pixel| color_at(picture, pixel.as_uvec2()).green);
        [old, new].map(|color| color < ground - 0.1)
    };
    draw(&mut stage, 30);
    let picture = take_picture(&mut stage);
    assert_eq!(shadows(&picture, stage.world()), [false, true]);
}

#[test]
#[ignore = "needs a graphics card"]
fn people_are_characters_once_there_is_a_wardrobe() {
    let place = vec3(3.0, 1.0, -2.0);
    let mut stage = open_with_someone_at(place);
    let you = |stage: &mut Stage| {
        // Commands of one frame only show in the next one.
        for _ in 0..3 {
            stage.update();
        }
        let world = stage.world();
        let mut figures = world.query::<(&Figure, &Character, Has<Mesh3d>, Has<Rig>)>();
        let mut figures = figures.iter(world);
        let (_, character, is_capsule, has_body) = figures
            .find(|(figure, ..)| figure.0 == PlayerId::YOU)
            .unwrap();
        (character.outfit.clone(), is_capsule, has_body)
    };
    stage.world().resource_mut::<Playback>().moment = Duration::from_secs(5);
    assert_eq!(you(&mut stage), (String::new(), true, false));
    let costumes = Costumes::sample();
    stage.world().resource_mut::<Cast>().show(costumes);
    let ground = (Vec3::ZERO, Vec3::ONE, false);
    stage.world().insert_resource(Land::of(&[ground]));
    assert_eq!(you(&mut stage), (String::new(), false, true));

    let hand = |stage: &mut Stage| {
        let world = stage.world();
        let mut bodies = world.query::<(&Figure, &Skeleton)>();
        let mut bodies = bodies.iter(world);
        let (_, body) = bodies
            .find(|(figure, _)| figure.0 == PlayerId::YOU)
            .unwrap();
        body.place(2)
            .unwrap()
            .turn
            .to_euler(EulerRot::ZYX)
            .0
            .to_degrees()
    };
    assert_eq!(hand(&mut stage), 0.0);
    // Waving began two seconds ago, and new clothes don't end it.
    stage.world().resource_mut::<Playback>().moment = Duration::ZERO;
    for outfit in ["", "top=sleeve"] {
        let begin = UnixTime::from_millis(10_000);
        let mut outfits = Outfits::default();
        outfits.add(PlayerId::YOU, begin, outfit);
        let recording = lycan_recording::samples::recording(&[(10_000, 0, &[(0, place)])]);
        let opened = Opened::follow(recording.into(), MapId::default(), live(&[]), outfits);
        let opened = opened.unwrap();
        let wave = Motion::Signal {
            name: "action".into(),
            value: Some("WAVE".into()),
            ago: Duration::from_secs(2),
        };
        opened.motions().add(PlayerId::YOU, begin, vec![wave]);
        stage.world().insert_resource(opened);
        assert_eq!(you(&mut stage), (outfit.to_owned(), false, true));
        let turn = hand(&mut stage);
        assert!((turn - 90.0).abs() < 0.1, "the hand is turned by {turn}");
    }

    // Their own body would be all around the eyes that one looks out of.
    let is_seen = |stage: &mut Stage| {
        for _ in 0..3 {
            stage.update();
        }
        let world = stage.world();
        let mut parts = world.query_filtered::<&InheritedVisibility, With<Rig>>();
        parts.iter(world).any(|part| part.get())
    };
    assert!(is_seen(&mut stage));
    stage.world().resource_mut::<Chosen>().pick(PlayerId::YOU);
    stage.world().resource_mut::<Settings>().viewpoint = Viewpoint::Eyes;
    assert!(!is_seen(&mut stage), "one sees oneself");
    stage.world().resource_mut::<Settings>().viewpoint = Viewpoint::Free;
    stage.world().resource_mut::<Cast>().clear();
    assert_eq!(you(&mut stage), ("top=sleeve".to_owned(), true, false));
}

#[test]
#[ignore = "needs a graphics card"]
fn a_name_goes_where_the_head_of_someone_who_sits_is() {
    let bone = |name: &str, parent, high: f32| Bone {
        name: name.to_owned(),
        parent,
        place: Vec3::Z * high / METERS,
        turn: Quat::IDENTITY,
    };
    let bones = vec![bone("root", None, 0.0), bone("head", Some(0), 1.5)];
    let body = Piece::new("", "", bones, Vec::new());
    let place = vec3(3.0, 1.0, -2.0);
    let mut stage = open_with_someone_at(place);
    let world = stage.world();
    world.resource_mut::<Playback>().pause();
    world.insert_resource(Land::of(&[(Vec3::ZERO, Vec3::ONE, false)]));
    let find = |heads: Heads| heads.find(PlayerId::YOU);
    assert_eq!(world.run_system_once(find).unwrap(), None);
    let wardrobe = Wardrobe::new(vec![(body, Vec::new())]);
    let costumes = Costumes::new(wardrobe);
    world.resource_mut::<Cast>().show(costumes);
    draw(&mut stage, 3);
    let head = |stage: &mut Stage| stage.world().run_system_once(find).unwrap().unwrap();
    let standing = head(&mut stage);
    assert!(
        standing.distance(place + Vec3::Y * 1.5) < 1e-3,
        "{standing}"
    );
    let world = stage.world();
    let mut bodies = world.query_filtered::<(&Transform, &mut Skeleton), With<Figure>>();
    for (stand, mut body) in bodies.iter_mut(world) {
        let mut pose = [0, 1].map(|bone| body.place(bone).unwrap());
        pose[1].place.z = 0.7 / METERS;
        body.pose(&pose);
        body.settle(stand);
    }
    let sitting = head(&mut stage);
    assert!(sitting.distance(place + Vec3::Y * 0.7) < 1e-3, "{sitting}");
}

#[test]
#[ignore = "needs a graphics card"]
fn a_launcher_is_in_the_hand_of_its_holder_until_they_put_it_down() {
    let place = vec3(3.0, 1.0, -2.0);
    let mut stage = open_with_someone_at(place);
    let world = stage.world();
    world.resource_mut::<Playback>().pause();
    world.resource_mut::<Playback>().moment = Duration::from_millis(500);
    world.insert_resource(Land::of(&[(Vec3::ZERO, Vec3::ONE, false)]));
    world.resource_mut::<Cast>().show(Costumes::sample());
    // The hand is 1.5 m before the body and 2 m high, and holds the launcher 0.5 m to its left.
    let hand = place + vec3(1.5, 2.0, 0.0);
    let held = hand + Vec3::NEG_Z * 0.5;
    let recorded = held + Vec3::Y * 0.2;
    let name: Arc<str> = "firework_launcher 1".into();
    let mut find = |state: &str| {
        let world = stage.world();
        let opened = world.resource::<Opened>();
        let begin = opened.begin;
        let mut motions = opened.motions();
        *motions = Default::default();
        motions.things.add(&name, begin, recorded, Quat::IDENTITY);
        let later = begin + Duration::from_secs(1);
        motions.things.add(&name, later, recorded, Quat::IDENTITY);
        let value = Motion::Value {
            name: "state".into(),
            value: Setting::Text(state.into()),
        };
        let soon = begin + Duration::from_millis(50);
        motions.add(Who::Thing(Arc::clone(&name)), soon, vec![value]);
        drop(motions);
        draw(&mut stage, 4);
        let world = stage.world();
        let mut all = world.query_filtered::<&Transform, With<Launcher>>();
        all.single(world).unwrap().translation
    };
    let there = find("AIMING");
    assert!(there.distance(held) < 1e-2, "{there} instead of {held}");
    let there = find("PLACED");
    assert!(
        there.distance(recorded) < 1e-3,
        "{there} and not {recorded}"
    );
}
