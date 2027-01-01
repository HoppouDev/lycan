//! Checks what happens when someone changes the objects of the map.

use bevy::ecs::system::RunSystemOnce;
use bevy::prelude::*;
use lycan_recording::turn::upright;
use lycan_recording::{METERS, place};
use lycan_render::{Backdrop, Land, Objects, Terrain};
use lycan_window::Field;

use super::{color_at, difference, draw, largest_difference, light, open_with_someone_at};
use super::{put_camera, take_last_picture, take_picture};
use crate::camera::{Click, Move, Touch};
use crate::interface::parts::marks::{Marks, click};
use crate::objects::handles::{Handle, Handles};
use crate::objects::{Edit, Inspector};
use crate::people::Selection;
use crate::recording::{Opened, Things};
use crate::stage::Stage;
use crate::view::View;

/// Are the numbers of the ground and of what is above it.
const GROUND: usize = 0;
const CROWN: usize = 1;

#[test]
#[ignore = "needs a graphics card"]
fn objects_move_and_hide_with_their_shadows() {
    let mut stage = open_with_someone_at(vec3(0.0, 0.0, 200.0));
    let ground = (Vec3::ZERO, Vec3::splat(4.0), false);
    // This is between the ground and the sun.
    let crown = (vec3(6.6, 7.5, 0.0), Vec3::splat(5.0), false);
    let world = stage.world();
    world.insert_resource(Land::of(&[ground, crown]).lit(light(), [0.1; 3]));
    let eye = Transform::from_xyz(0.0, 9.0, 0.0).looking_to(Vec3::NEG_Y, Vec3::NEG_Z);
    put_camera(world, eye);
    let middle = |picture: &Image| color_at(picture, picture.size() / 2);
    let first = take_last_picture(&mut stage);
    let shady = middle(&first);
    let version = |world: &mut World| {
        let mut view = world.query_filtered::<&Backdrop, With<View>>();
        view.single(world).unwrap().version()
    };

    stage.world().resource_mut::<Objects>().show(CROWN, false);
    let hidden = middle(&take_last_picture(&mut stage));
    assert!(difference(shady, hidden) > 0.1, "{hidden:?} is still shady");
    stage.world().resource_mut::<Objects>().reset(CROWN);
    let again = take_last_picture(&mut stage);
    assert!(largest_difference(&first, &again) < 0.02);

    // Voxels only start over once it stays somewhere, but its shadow follows it at once.
    let before = version(stage.world());
    let mut objects = stage.world().resource_mut::<Objects>();
    objects.hold(true);
    let mut place = objects.place(CROWN).unwrap();
    place.translation += vec3(0.0, 30.0, 0.0) / METERS;
    objects.put(CROWN, &place);
    draw(&mut stage, 5);
    let moved = middle(&take_picture(&mut stage));
    assert!(
        difference(hidden, moved) < 0.05,
        "{moved:?} is not {hidden:?}"
    );
    assert_eq!(version(stage.world()), before);
    stage.world().resource_mut::<Objects>().hold(false);
    draw(&mut stage, 5);
    assert!(version(stage.world()) > before);

    stage.world().resource_mut::<Objects>().reset(CROWN);
    let last = take_last_picture(&mut stage);
    assert!(largest_difference(&first, &last) < 0.02);
}

#[test]
#[ignore = "needs a graphics card"]
fn a_carried_shell_throws_its_shadow_where_it_is() {
    let mut stage = open_with_someone_at(vec3(0.0, 0.0, 200.0));
    let ground = (Vec3::ZERO, Vec3::splat(4.0), false);
    // This is between the ground and the sun.
    let shell = (vec3(6.6, 7.5, 0.0), Vec3::splat(5.0), false);
    let world = stage.world();
    world.insert_resource(Land::of(&[ground, shell]).lit(light(), [0.1; 3]));
    let eye = Transform::from_xyz(0.0, 9.0, 0.0).looking_to(Vec3::NEG_Y, Vec3::NEG_Z);
    put_camera(world, eye);
    let middle = |picture: &Image| color_at(picture, picture.size() / 2);
    let shady = middle(&take_last_picture(&mut stage));
    let known = stage.world().resource::<Objects>().place(CROWN).unwrap();
    let mut picture = |higher: f32| {
        let opened = stage.world().resource::<Opened>();
        let place = place(known.translation) + Vec3::Y * higher;
        let mut things = Things::default();
        let name = format!("ball {CROWN} {CROWN:08x}").into();
        things.add(&name, opened.begin, place, upright(known.rotation));
        opened.motions().things = things;
        middle(&take_last_picture(&mut stage))
    };
    let sunny = picture(30.0);
    assert!(difference(shady, sunny) > 0.1, "{sunny:?} is still shady");
    let again = picture(0.0);
    assert!(
        difference(shady, again) < 0.02,
        "{again:?} is not {shady:?}"
    );
}

#[test]
#[ignore = "needs a graphics card"]
fn rays_find_objects_where_they_are_now() {
    let mut stage = open_with_someone_at(vec3(0.0, 0.0, 200.0));
    let shapes = [Vec3::ZERO, vec3(0.0, 9.0, 0.0)].map(|place| (place, Vec3::splat(2.0), false));
    stage.world().insert_resource(Land::of(&shapes));
    assert_eq!(find(&mut stage, 0.0), Some(CROWN));
    let mut objects = stage.world().resource_mut::<Objects>();
    let mut place = objects.place(CROWN).unwrap();
    place.translation.x += 6.0 / METERS;
    objects.put(CROWN, &place);
    assert_eq!(find(&mut stage, 0.0), Some(GROUND));
    assert_eq!(find(&mut stage, 6.0), Some(CROWN));
    stage.world().resource_mut::<Objects>().show(CROWN, false);
    assert_eq!(find(&mut stage, 6.0), None);
}

/// Returns the object that a ray from above finds at a place.
fn find(stage: &mut Stage, x: f32) -> Option<usize> {
    draw(stage, 3);
    let ray = Ray3d::new(vec3(x, 20.0, 0.0), Dir3::NEG_Y);
    let find = move |mut terrain: Terrain| terrain.object(ray);
    stage.world().run_system_once(find).unwrap()
}

#[test]
#[ignore = "needs a graphics card"]
fn clicks_pick_objects_which_get_a_box_and_a_visit() {
    let mut stage = open_with_someone_at(vec3(0.0, 0.0, 200.0));
    let shapes = [Vec3::ZERO, vec3(5.0, 3.0, 0.0)].map(|place| (place, Vec3::splat(2.0), false));
    let world = stage.world();
    world.insert_resource(Land::of(&shapes));
    world.init_resource::<Marks>();
    let eye = Transform::from_xyz(0.0, 20.0, 0.0).looking_to(Vec3::NEG_Y, Vec3::NEG_Z);
    put_camera(world, eye);
    let before = take_last_picture(&mut stage);
    let click = |stage: &mut Stage, place: Vec3| {
        let world = stage.world();
        let mut view = world.query_filtered::<(&Camera, &GlobalTransform), With<View>>();
        let (camera, eye) = view.single(world).unwrap();
        let place = camera.world_to_viewport(eye, place).unwrap();
        world.write_message(Click {
            place,
            selection: Selection::Replace,
            again: None,
        });
        world.run_system_once(click).unwrap();
        draw(stage, 1);
        stage.world().resource::<Inspector>().picked()
    };
    let crown = shapes[CROWN].0;
    assert_eq!(click(&mut stage, crown), None, "the list shows people");
    stage.world().resource_mut::<Inspector>().is_open = true;
    assert_eq!(click(&mut stage, crown), Some(CROWN));
    // Nothing is there, so everything stays as it is.
    assert_eq!(click(&mut stage, vec3(-6.0, 0.0, 0.0)), Some(CROWN));
    let boxed = take_last_picture(&mut stage);
    assert!(largest_difference(&before, &boxed) > 0.3, "there is no box");

    stage.world().write_message(Move::To {
        place: crown,
        distance: 6.0,
    });
    draw(&mut stage, 40);
    let world = stage.world();
    let mut view = world.query_filtered::<&Transform, With<View>>();
    let eye = view.single(world).unwrap();
    assert!(
        eye.translation.distance(crown + Vec3::Y * 6.0) < 0.01,
        "{eye:?}"
    );

    let edit = Edit::read(CROWN as i32, Field::Z, "-100", 0).unwrap();
    world.write_message(edit);
    draw(&mut stage, 2);
    let place = stage.world().resource::<Objects>().place(CROWN).unwrap();
    assert!((place.translation.z + 100.0).abs() < 0.01, "{place:?}");
}

#[test]
#[ignore = "needs a graphics card"]
fn dragging_an_arrow_moves_the_object_and_not_the_camera() {
    let mut stage = open_with_someone_at(vec3(0.0, 0.0, 200.0));
    let shapes = [Vec3::ZERO, vec3(2.0, 3.0, 0.0)].map(|place| (place, Vec3::splat(2.0), false));
    let world = stage.world();
    world.insert_resource(Land::of(&shapes));
    let eye = Transform::from_xyz(0.0, 9.0, 14.0).looking_at(Vec3::ZERO, Vec3::Y);
    put_camera(world, eye);
    let before = take_last_picture(&mut stage);
    let mut inspector = stage.world().resource_mut::<Inspector>();
    inspector.is_open = true;
    inspector.pick(Some(CROWN));
    let handled = take_last_picture(&mut stage);
    assert!(
        largest_difference(&before, &handled) > 0.3,
        "there are no handles"
    );

    // This looks for the arrow everywhere, as someone with a mouse does.
    let places_of = |handles: &Handles| {
        let places = (0..200 * 200).map(|at| vec2((at % 200) as f32, (at / 200) as f32) * 4.0);
        let is_arrow = |place: &Vec2| handles.at(*place) == Some(Handle::Move(0));
        places.filter(is_arrow).collect::<Vec<_>>().into_iter()
    };
    let start = places_of(stage.world().resource::<Handles>()).next();
    let start = start.expect("there is no arrow");
    let first = stage.world().resource::<Objects>().place(CROWN).unwrap();
    let touches = [
        Touch::Press {
            place: start,
            picks: true,
        },
        Touch::Move(start + vec2(20.0, 0.0)),
        Touch::Move(start + vec2(40.0, 3.0)),
        Touch::Release(Selection::Replace),
    ];
    for touch in touches {
        stage.world().write_message(touch);
        draw(&mut stage, 1);
    }
    let world = stage.world();
    let mut view = world.query_filtered::<&Transform, With<View>>();
    let now = view.single(world).unwrap();
    assert!(
        now.translation.distance(eye.translation) < 1e-3,
        "the camera moved"
    );
    assert_eq!(world.resource::<Inspector>().picked(), Some(CROWN));
    let moved = world.resource::<Objects>().place(CROWN).unwrap();
    let by = moved.translation - first.translation;
    assert!(by.x > 5.0 && by.y.abs() < 1e-3 && by.z.abs() < 1e-3, "{by}");

    // Another button far from all handles ends the drag, or voxels would wait forever.
    let handles = world.resource::<Handles>();
    let start = places_of(handles).next().expect("there is no arrow");
    let press = |place| Touch::Press { place, picks: true };
    for (touch, is_held) in [
        (press(start), false),
        (Touch::Move(start + vec2(20.0, 0.0)), true),
        (press(Vec2::ZERO), false),
        (Touch::Release(Selection::Replace), false),
    ] {
        stage.world().write_message(touch);
        draw(&mut stage, 1);
        assert_eq!(stage.world().resource::<Objects>().is_held(), is_held);
    }
    let world = stage.world();

    world.resource_mut::<Objects>().reset(CROWN);
    world.resource_mut::<Inspector>().is_open = false;
    draw(&mut stage, 2);
    let after = take_last_picture(&mut stage);
    assert!(
        largest_difference(&before, &after) < 0.02,
        "something is left"
    );
}

#[test]
#[ignore = "needs a graphics card"]
fn colliders_are_lines_that_the_map_can_hide() {
    let mut stage = open_with_someone_at(vec3(0.0, 0.0, 200.0));
    // The second one is behind the first one.
    let near = (Vec3::ZERO, Vec3::splat(4.0), false);
    let far = (vec3(0.0, -6.0, 0.0), Vec3::splat(2.0), false);
    let world = stage.world();
    world.insert_resource(Land::of(&[near, far]));
    let eye = Transform::from_xyz(0.0, 12.0, 0.0).looking_to(Vec3::NEG_Y, Vec3::NEG_Z);
    put_camera(world, eye);
    let before = take_last_picture(&mut stage);
    let mut with = |object: usize, is_outlined: bool| {
        let mut objects = stage.world().resource_mut::<Objects>();
        objects.outline(object, is_outlined);
        assert_eq!(objects.differs(object), is_outlined);
        take_last_picture(&mut stage)
    };
    let behind = with(1, true);
    assert!(
        largest_difference(&before, &behind) < 0.02,
        "a wall doesn't hide it"
    );
    let in_front = with(0, true);
    assert!(
        largest_difference(&before, &in_front) > 0.2,
        "there are no lines"
    );
    with(0, false);
    let after = with(1, false);
    assert!(largest_difference(&before, &after) < 0.02, "lines are left");
}
