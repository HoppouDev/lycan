//! Checks what covers what, and that each layer can be hidden.

use std::time::{Duration, Instant};

use bevy::diagnostic::DiagnosticsStore;
use bevy::prelude::*;
use bevy::render::occlusion_culling::OcclusionCulling;
use lycan_render::{Land, Look, MapView, colors};

use super::{
    color_at, difference, draw, largest_difference, open_with_someone_at, put_camera,
    take_last_picture,
};
use crate::playback::Playback;
use crate::settings::Settings;
use crate::view::View;

#[test]
#[ignore = "needs a graphics card"]
fn the_map_hides_fog_and_people_until_it_is_hidden() {
    let mut stage = open_with_someone_at(Vec3::Y);
    // Time is at the feet, and their body is above.
    let eye = Transform::from_translation(vec3(0.0, 1.0, 9.0)).looking_to(Vec3::NEG_Z, Vec3::Y);
    put_camera(stage.world(), eye);
    let mut shoot = |moment, land: Option<Land>, has_map| {
        let world = stage.world();
        world.resource_mut::<Playback>().moment = moment;
        world.resource_mut::<Settings>().has_map = has_map;
        if let Some(land) = land {
            world.insert_resource(land);
        }
        take_last_picture(&mut stage)
    };
    let wall = [(vec3(0.0, 1.0, 5.0), vec3(6.0, 6.0, 1.0), false)];
    let [there, gone] = [7500, 20_000].map(Duration::from_millis);
    let without = shoot(gone, None, true);
    let wall = shoot(gone, Some(Land::of(&wall)), true);
    let person = shoot(there, None, true);
    let visible = shoot(there, None, false);
    let hidden = shoot(gone, None, false);

    let middle = |picture: &Image| color_at(picture, picture.size() / 2);
    let yellow = |color: Srgba| color.red.min(color.green) - color.blue;
    assert!(yellow(middle(&without)) > 0.1, "there is no fog");
    assert!(yellow(middle(&wall)) < 0.05, "the wall hides no fog");
    let world = stage.world();
    let mut view = world.query_filtered::<(&Camera, &GlobalTransform), With<View>>();
    let (camera, transform) = view.single(world).unwrap();
    let body = camera.world_to_viewport(transform, Vec3::Y * 1.8);
    let body = |picture: &Image| color_at(picture, body.unwrap().as_uvec2());
    let shine = difference(body(&person), body(&wall));
    assert!(shine < 0.02, "someone shines through the wall by {shine}");
    let shown = difference(body(&visible), body(&hidden));
    assert!(shown > 0.05, "nobody is there without the wall");
    let change = largest_difference(&without, &hidden);
    assert!(change < 0.02, "a hidden map changes a pixel by {change}");
}

#[test]
#[ignore = "needs a graphics card"]
fn every_layer_can_be_hidden_while_the_camera_rests() {
    let mut stage = open_with_someone_at(vec3(0.0, 1.0, 0.0));
    let eye = Transform::from_xyz(0.0, 2.0, 9.0).looking_to(Vec3::NEG_Z, Vec3::Y);
    put_camera(stage.world(), eye);
    let mut shoot = |change: fn(&mut Settings)| {
        change(&mut stage.world().resource_mut::<Settings>());
        take_last_picture(&mut stage)
    };
    let all = shoot(|settings| settings.look = Look::Fog);
    let no_voxels = shoot(|settings| settings.has_voxels = false);
    let nothing = shoot(|settings| (settings.has_people, settings.has_trails) = (false, false));
    let again = shoot(|settings| {
        (
            settings.has_voxels,
            settings.has_people,
            settings.has_trails,
        ) = (true, true, true);
    });
    assert!(largest_difference(&all, &no_voxels) > 0.1, "voxels stay");
    assert!(
        largest_difference(&no_voxels, &nothing) > 0.1,
        "people stay"
    );
    let corner = color_at(&nothing, UVec2::ZERO);
    let size = nothing.size();
    let mut pixels = (0..size.y).flat_map(|y| (0..size.x).map(move |x| uvec2(x, y)));
    let is_empty = pixels.all(|pixel| difference(color_at(&nothing, pixel), corner) < 0.02);
    assert!(is_empty, "something is left");
    let change = largest_difference(&all, &again);
    assert!(change < 0.02, "a pixel changed by {change}");
}

#[test]
#[ignore = "needs a graphics card"]
fn cut_trees_come_and_go_while_the_camera_rests() {
    let mut stage = open_with_someone_at(vec3(0.0, 0.0, 200.0));
    let crown = [(Vec3::ZERO, Vec3::splat(6.0), true)];
    stage.world().insert_resource(Land::of(&crown));
    let eye = Transform::from_xyz(0.0, 0.0, 15.0).looking_to(Vec3::NEG_Z, Vec3::Y);
    put_camera(stage.world(), eye);
    let mut shoot = |cuts_trees| {
        stage.world().resource_mut::<Settings>().cuts_trees = cuts_trees;
        let picture = take_last_picture(&mut stage);
        color_at(&picture, picture.size() / 2)
    };
    let [cut, whole, again] = [true, false, true].map(&mut shoot);
    assert!(difference(cut, whole) > 0.05, "no crown appears");
    assert!(difference(cut, again) < 0.02, "the crown stays");
}

#[test]
#[ignore = "needs a graphics card"]
fn what_is_hidden_on_the_map_is_not_drawn_and_not_missed() {
    let mut stage = open_with_someone_at(vec3(0.0, 1.0, 20.0));
    // Many small shapes are behind a wall, and some look out beside it.
    let small = (0..400).map(|i| {
        let place = vec3((i % 20) as f32 - 10.0, (i / 20) as f32 - 10.0, -6.0);
        (place, Vec3::splat(0.8), false)
    });
    let wall = (Vec3::ZERO, vec3(18.0, 18.0, 1.0), false);
    let shapes: Vec<_> = small.chain([wall]).collect();
    stage.world().insert_resource(Land::of(&shapes));
    let mut shoot = |is_culled: bool| {
        let world = stage.world();
        let mut maps = world.query_filtered::<Entity, With<MapView>>();
        let map = maps.single(world).unwrap();
        if !is_culled {
            world.entity_mut(map).remove::<OcclusionCulling>();
        }
        // What was hidden in the last frame decides, so the camera has to stay for some.
        let eye = Transform::from_xyz(0.0, 0.0, 15.0).looking_to(Vec3::NEG_Z, Vec3::Y);
        put_camera(world, eye.with_translation(eye.translation + Vec3::X));
        draw(&mut stage, 1);
        put_camera(stage.world(), eye);
        let start = Instant::now();
        let picture = take_last_picture(&mut stage);
        let store = stage.world().resource::<DiagnosticsStore>();
        let corners = store.iter().filter(|diagnostic| {
            let path = diagnostic.path().as_str();
            path.contains("main_opaque_pass_3d") && path.ends_with("vertex_shader_invocations")
        });
        // The camera of the view has the same path, so only the average tells something.
        let frames = corners.flat_map(|corners| corners.measurements());
        let frames = frames.filter(|frame| frame.time > start);
        let frames: Vec<f64> = frames.map(|frame| frame.value).collect();
        (picture, frames.iter().sum::<f64>() / frames.len() as f64)
    };
    let ((culled, few), (all, many)) = (shoot(true), shoot(false));
    assert!(
        few > 0.0 && few * 2.0 < many,
        "{few} of {many} corners are drawn"
    );
    let back = colors::color(colors::NIGHT).to_srgba();
    let wall = difference(color_at(&all, all.size() / 2), back);
    assert!(wall > 0.05, "there is no wall");
    let change = largest_difference(&culled, &all);
    assert!(change < 0.02, "culling changes a pixel by {change}");
}

#[test]
#[ignore = "needs a graphics card"]
fn a_map_alone_looks_the_same_as_with_voxels_out_of_sight() {
    let mut stage = open_with_someone_at(vec3(0.0, 0.0, 200.0));
    let wall = [(Vec3::ZERO, vec3(8.0, 4.0, 1.0), false)];
    stage.world().insert_resource(Land::of(&wall));
    let eye = Transform::from_xyz(0.0, 0.0, 15.0).looking_to(Vec3::NEG_Z, Vec3::Y);
    put_camera(stage.world(), eye);
    let mut shoot = |has_voxels| {
        let mut settings = stage.world().resource_mut::<Settings>();
        (settings.has_smooth_edges, settings.has_voxels) = (false, has_voxels);
        take_last_picture(&mut stage)
    };
    let (with, alone) = (shoot(true), shoot(false));
    let [middle, corner] = [alone.size() / 2, UVec2::ONE].map(|pixel| color_at(&alone, pixel));
    assert!(difference(middle, corner) > 0.05, "there is no wall");
    let change = largest_difference(&with, &alone);
    assert!(change < 0.01, "a pixel changed by {change}");
}
