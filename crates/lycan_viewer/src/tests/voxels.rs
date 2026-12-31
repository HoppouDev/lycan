//! Checks that voxels look like the time that was calculated.

use std::sync::Weak;
use std::time::Duration;

use bevy::prelude::*;
use lycan_recording::Moment;
use lycan_render::{Land, Look, Rays, colors};

use super::{
    color_at, difference, is_drawing, largest_difference, open_walk, put_camera, run_until,
    take_last_picture, take_picture,
};
use crate::camera::Move;
use crate::map::Reading;
use crate::playback::Playback;
use crate::settings::Settings;
use crate::view::{Dimensions, View};
use crate::workshop::{Built, Places, Workshop};

#[test]
#[ignore = "needs a graphics card"]
fn the_surface_is_where_the_voxels_are_and_has_the_color_of_much_time() {
    let place = vec3(3.0, 1.0, -2.0);
    // Someone runs past, whose short time gets the first color, and nobody is in the way at the end.
    let people: Vec<_> = (0..=200)
        .map(|i| [(0, place), (1, vec3(i as f32 * 0.4 - 40.0, 1.0, -12.0))])
        .collect();
    let mut stage = open_walk(&people, &[(20_000, 0, &[][..])]);
    run_until(&mut stage, |world| world.contains_resource::<Built>());

    // The camera goes to everything first, and must not do that after it was put somewhere.
    run_until(&mut stage, |world| !is_drawing(world));
    stage.world().resource_mut::<Playback>().moment = Duration::from_secs(20);
    let eye = Transform::from_translation(place + vec3(1.0, 1.0, 3.0)).looking_at(place, Vec3::Y);
    let world = stage.world();
    put_camera(world, eye);
    stage.update();
    run_until(&mut stage, |world| !is_drawing(world));
    let picture = take_picture(&mut stage);

    let world = stage.world();
    let mut view = world.query_filtered::<(&Camera, &GlobalTransform, &Rays), With<View>>();
    let (camera, transform, rays) = view.single(world).unwrap();
    let voxels = world.resource::<Built>().voxels.upgrade().unwrap();
    let voxels = voxels.read().unwrap();
    let back = colors::color(colors::NIGHT).to_srgba();
    let is_drawn = |pixel: UVec2| {
        let color = color_at(&picture, pixel);
        (color.to_vec3() - back.to_vec3()).length() > 0.05
    };
    let is_hit = |pixel: UVec2| {
        let ray = camera.viewport_to_world(transform, pixel.as_vec2() + 0.5);
        let ray = ray.unwrap();
        voxels.hit(ray.origin, *ray.direction, rays.least).is_some()
    };
    let size = picture.size();
    let pixels = (0..size.y)
        .step_by(4)
        .flat_map(|y| (0..size.x).step_by(4).map(move |x| uvec2(x, y)));
    let pixels: Vec<UVec2> = pixels.collect();
    let hits = pixels.iter().filter(|pixel| is_hit(**pixel)).count();
    let wrong = pixels
        .iter()
        .filter(|pixel| is_hit(**pixel) != is_drawn(**pixel))
        .count();
    assert!(hits > 200, "only {hits} pixels show the surface");
    // Only pixels at the edge may differ, because the processor doesn't blend between voxels.
    assert!(wrong * 5 < hits, "{wrong} of {hits} pixels are wrong");

    // The place with the most time has the last color of Viridis, which is yellow.
    let middle = camera.world_to_viewport(transform, place).unwrap();
    let middle = middle.as_uvec2();
    let color = color_at(&picture, middle);
    assert!(
        color.red > 2.0 * color.blue && color.green > 2.0 * color.blue,
        "{color:?} is not yellow"
    );
}

#[test]
#[ignore = "needs a graphics card"]
fn the_map_in_2d_adds_up_what_is_above_each_other_and_keeps_its_angle() {
    // A crowd and someone who runs past get the last and the first color, and so nobody else does.
    let (alone, below) = (vec3(4.0, 1.0, 0.0), vec3(-4.0, 1.0, 0.0));
    let up = |meters: f32| below + Vec3::Y * meters;
    let people: Vec<_> = (0..=200)
        .map(|i| {
            let runner = vec3(i as f32 * 0.4 - 40.0, 1.0, -12.0);
            let crowd = (5..60).map(|player| (player, vec3(0.0, 1.0, 9.0)));
            let others = [
                (0, alone),
                (1, below),
                (2, up(5.0)),
                (3, up(10.0)),
                (4, runner),
            ];
            others.into_iter().chain(crowd).collect::<Vec<_>>()
        })
        .collect();
    let mut stage = open_walk(&people, &[(20_000, 0, &[][..])]);
    run_until(&mut stage, |world| world.contains_resource::<Built>());
    run_until(&mut stage, |world| !is_drawing(world));
    stage.world().resource_mut::<Playback>().moment = Duration::from_secs(20);
    let moves = [
        Move::Above,
        Move::Turn(45.0),
        Move::Tilt(30.0),
        Move::Zoom(0.9),
    ];
    for ask in moves {
        stage.world().write_message(ask);
        stage.update();
    }
    run_until(&mut stage, |world| !is_drawing(world));
    let picture = take_picture(&mut stage);

    let world = stage.world();
    let mut view = world.query_filtered::<(&Camera, &GlobalTransform), With<View>>();
    let (camera, transform) = view.single(world).unwrap();
    assert!(Dimensions::of(camera).is_flat());
    assert!(transform.forward().dot(Vec3::NEG_Y) > 0.9999);
    assert!(transform.up().dot(Vec3::NEG_Z) > 0.9999);
    let on_view = |place| camera.world_to_viewport(transform, place).unwrap();
    // Without perspective, the height of a place doesn't matter.
    assert!(on_view(below).distance(on_view(up(10.0))) < 0.1);
    let [more, less] = [below, alone].map(|place| {
        let color = color_at(&picture, on_view(place).as_uvec2());
        color.red + color.green
    });
    assert!(more > less + 0.05, "{more} is not brighter than {less}");

    // Going back to 3D brings the perspective back.
    stage.world().write_message(Move::Above);
    stage.update();
    run_until(&mut stage, |world| !is_drawing(world));
    let (camera, transform) = view.single(stage.world()).unwrap();
    assert!(!Dimensions::of(camera).is_flat());
    assert!(transform.forward().dot(Vec3::NEG_Y) < 0.9);
}

#[test]
#[ignore = "needs a graphics card"]
fn someone_in_front_of_the_fog_hides_it() {
    let place = Vec3::Y;
    let front = [(2, vec3(0.0, 0.2, 3.0))];
    // Someone stands behind for long, someone runs past, and a third one comes to the front later.
    let people: Vec<_> = (0..=200)
        .map(|i| [(0, place), (1, vec3(i as f32 * 0.4 - 40.0, 1.0, -12.0))])
        .collect();
    let mut stage = open_walk(
        &people,
        &[
            (20_000, 0, &front[..]),
            (20_050, 0, &front[..]),
            (30_000, 0, &[][..]),
        ],
    );
    stage.world().resource_mut::<Settings>().look = Look::Fog;
    run_until(&mut stage, |world| world.contains_resource::<Built>());
    run_until(&mut stage, |world| !is_drawing(world));
    // Time is at the feet of whoever stands behind, and the body of the other person is before it.
    let eye = Transform::from_translation(vec3(0.0, 1.0, 9.0)).looking_to(Vec3::NEG_Z, Vec3::Y);
    let world = stage.world();
    put_camera(world, eye);
    let [with, without] = [20_020, 30_000].map(|moment| {
        let moment = Duration::from_millis(moment);
        stage.world().resource_mut::<Playback>().moment = moment;
        stage.update();
        run_until(&mut stage, |world| !is_drawing(world));
        let picture = take_picture(&mut stage);
        color_at(&picture, picture.size() / 2)
    });
    let yellow = |color: Srgba| color.red.min(color.green) - color.blue;
    assert!(yellow(without) > 0.2, "{without:?} is no fog");
    assert!(yellow(with) < 0.1, "{with:?} is not the figure");
}

#[test]
#[ignore = "needs a graphics card"]
fn voxels_are_only_built_while_they_are_shown_and_the_map_needs_none() {
    let mut stage = open_walk(&vec![[(0, Vec3::ZERO)]; 200], &[(20_000, 0, &[][..])]);
    stage.world().resource_mut::<Settings>().has_voxels = false;
    run_until(&mut stage, |world| {
        world.contains_resource::<Places>() && !world.resource::<Reading>().is_going_on()
    });
    let shapes = [(Vec3::ZERO, Vec3::splat(2.0), false)];
    stage.world().insert_resource(Land::of(&shapes));
    // The camera still finds everything, which is in the middle then.
    let picture = take_last_picture(&mut stage);
    let [middle, corner] = [picture.size() / 2, UVec2::ZERO].map(|pixel| color_at(&picture, pixel));
    assert!(difference(middle, corner) > 0.05, "there is no map");
    assert!(!stage.world().contains_resource::<Built>());

    for _ in 0..2 {
        stage.world().resource_mut::<Settings>().has_voxels = true;
        run_until(&mut stage, |world| world.contains_resource::<Built>());
        let voxels = Weak::clone(&stage.world().resource::<Built>().voxels);
        stage.world().resource_mut::<Settings>().has_voxels = false;
        // Threads let go of them a bit later.
        run_until(&mut stage, |_| voxels.strong_count() == 0);
        let world = stage.world();
        assert!(!world.contains_resource::<Built>());
        assert!(!world.resource::<Workshop>().is_busy());
    }
}

#[test]
#[ignore = "needs a graphics card"]
fn voxels_that_change_step_by_step_look_like_those_built_at_once() {
    // Someone goes so far that each step only reaches some of the bricks and of the blocks of them.
    let people: Vec<_> = (0..=400)
        .map(|i| [(0, vec3(i as f32 * 0.2 - 72.0, 1.0, 0.0))])
        .collect();
    let [slowly, at_once] = [&[2, 12, 8, 18, 20][..], &[20]].map(|ends| {
        let mut stage = open_walk(&people, &[(30_000, 0, &[][..])]);
        for end in ends {
            stage.world().resource_mut::<Settings>().time =
                Moment::BEGIN..Moment::from_millis(end * 1000);
            stage.update();
            run_until(&mut stage, |world| {
                world.contains_resource::<Built>() && !world.resource::<Workshop>().is_busy()
            });
        }
        run_until(&mut stage, |world| !is_drawing(world));
        let world = stage.world();
        world.resource_mut::<Playback>().moment = Duration::from_secs(30);
        let place = vec3(-4.0, 1.0, 0.0);
        let eye = Transform::from_translation(place + vec3(0.0, 5.0, 9.0));
        put_camera(world, eye.looking_at(place, Vec3::Y));
        stage.update();
        run_until(&mut stage, |world| !is_drawing(world));
        take_picture(&mut stage)
    });
    let ends = [UVec2::ZERO, at_once.size() / 2].map(|pixel| color_at(&at_once, pixel));
    assert!(difference(ends[0], ends[1]) > 0.1, "there are no voxels");
    let most = largest_difference(&slowly, &at_once);
    assert!(most < 0.02, "a pixel differs by {most}");
}
