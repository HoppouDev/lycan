//! Has the clock that moves water and leaves.

use bevy::prelude::*;
use lycan_render::Rest;

use crate::picture::Painter;
use crate::view::View;

/// Lets water flow and wind blow while the window has the focus.
///
/// Both follow the clock that Bevy sends to all shaders, because changing materials would make
/// Bevy prepare all of their copies again.
/// Nothing may move while a picture is painted, because it is an average of many frames.
pub(crate) fn flow(
    mut time: ResMut<Time<Virtual>>,
    view: Single<&Rest, With<View>>,
    painters: Query<(), With<Painter>>,
) {
    match view.is_live && painters.is_empty() {
        true => time.unpause(),
        false => time.pause(),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bevy::time::{TimePlugin, TimeUpdateStrategy};

    use super::*;

    /// Returns how many seconds the wind blows in frames that each take this long.
    fn wind_after(rest: Rest, frames: u32, frame: Duration) -> f32 {
        let mut app = App::new();
        app.add_plugins(TimePlugin)
            .insert_resource(TimeUpdateStrategy::ManualDuration(frame))
            .add_systems(PostUpdate, flow);
        app.world_mut().spawn((View, rest));
        // The clock only stands still after a first frame.
        app.update();
        // This is what Bevy sends to the shaders.
        let now = |app: &App| app.world().resource::<Time>().elapsed_secs_wrapped();
        let start = now(&app);
        (0..frames).for_each(|_| app.update());
        now(&app) - start
    }

    #[test]
    fn wind_is_as_fast_as_in_the_game_whatever_the_frame_rate_is() {
        // The clock of the game counts real seconds.
        let mut rest = Rest::new(1);
        rest.is_live = true;
        for frames in [20, 60, 180] {
            let seconds = wind_after(rest.clone(), frames * 3, Duration::from_secs(1) / frames);
            assert!((seconds - 3.0).abs() < 1e-3, "{seconds} s at {frames} Hz");
        }
    }

    #[test]
    fn nothing_moves_while_the_map_is_paused() {
        let seconds = wind_after(Rest::new(1), 60, Duration::from_millis(16));
        assert!(seconds.abs() < f32::EPSILON, "{seconds} s passed");
    }
}
