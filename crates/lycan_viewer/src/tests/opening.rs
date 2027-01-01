//! Checks what is shown after something was opened.

use super::*;
use crate::recording::live::samples::live;
use crate::recording::{MapChoice, Opened, Outfits};
use crate::status::Status;

#[test]
#[ignore = "needs a graphics card"]
fn the_running_game_goes_away_when_a_file_cannot_be_opened() {
    let someone = || recording(&[(0, 0, &[(0, Vec3::ZERO)]), (1000, 0, &[(0, Vec3::ZERO)])]);
    let mut stage = open(someone());
    let missing = || Open(Source::File("missing.lycan".into(), MapChoice::Longest));
    let is_problem = |world: &mut World| matches!(world.resource(), Status::Problem(_));
    run_until(&mut stage, |world| world.contains_resource::<Opened>());
    stage.world().write_message(missing());
    run_until(&mut stage, is_problem);
    // A recording is still whole.
    assert!(stage.world().contains_resource::<Opened>());

    let map = MapId::default();
    let game = Opened::follow(Arc::new(someone()), map, live(&[]), Outfits::default());
    stage.world().insert_resource(game.unwrap());
    stage.world().write_message(missing());
    stage.update();
    run_until(&mut stage, is_problem);
    assert!(!stage.world().contains_resource::<Opened>());
}
