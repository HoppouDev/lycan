//! Shows how voxels look, and explains them on the lower edge of the view.

use bevy::prelude::*;
use lycan_render::colors::heat_at_night;
use lycan_render::{Land, Look, Shadows};
use lycan_volume::{FARTHEST, density};
use lycan_window::Show;
use slint::{Color, ComponentHandle};

use super::{Front, model};
use crate::camera::{Middle, Pilot};
use crate::map::Reading;
use crate::settings::{
    Detail, LEAST, Resolution, Settings, TextureQuality, Viewpoint, WeatherChoice,
};
use crate::text::about;
use crate::view::{View, height};
use crate::workshop::{Built, Places};

/// Are the lengths that the scale of a map can have in meters.
pub(crate) const SCALES: [f32; 7] = [200.0, 100.0, 50.0, 20.0, 10.0, 5.0, 2.0];
/// Is by which factor the least time changes with each step, because times differ by thousands.
const FACTOR: f32 = 1.584_893_2;
/// Counts the colors of the legend.
const SHADES: usize = 10;
/// Are the shortest and the longest scale, in pixels and as a part of the width of the view.
const SCALE: (f32, f32) = (32.0, 0.12);

/// Has the looks in the order of their buttons.
pub(crate) const LOOKS: [Look; 2] = [Look::Surface, Look::Fog];
/// Has the sizes of voxels in the order of their buttons.
pub(crate) const DETAILS: [Detail; 3] = [Detail::Coarse, Detail::Medium, Detail::Fine];

/// Has how many pixels can be drawn in the order of their buttons.
pub(crate) const RESOLUTIONS: [Resolution; 3] = [
    Resolution::Full,
    Resolution::ThreeQuarters,
    Resolution::Half,
];
/// Has how sharp textures can be in the order of their buttons.
pub(crate) const TEXTURES: [TextureQuality; 3] = [
    TextureQuality::Low,
    TextureQuality::Medium,
    TextureQuality::High,
];

/// Has how good shadows can be in the order of the slider, with what it says.
pub(crate) const SHADOWS: [(Shadows, &str); 5] = [
    (Shadows::Low, "Low"),
    (Shadows::Medium, "Medium"),
    (Shadows::High, "High"),
    (Shadows::Ultra, "Ultra"),
    (Shadows::Whole, "Whole map, unlike the game"),
];

/// Has the weathers in the order of their buttons.
pub(crate) const WEATHERS: [WeatherChoice; 4] = [
    WeatherChoice::Real,
    WeatherChoice::Clear,
    WeatherChoice::Rain,
    WeatherChoice::Fog,
];

/// Returns the least time that shows for a step of its slider, in seconds for a cubic meter.
pub(crate) fn least(step: i32) -> f32 {
    (LEAST.start() * FACTOR.powi(step)).clamp(*LEAST.start(), *LEAST.end())
}

/// Returns the step for a least time.
fn step(least: f32) -> f32 {
    (least / LEAST.start()).log(FACTOR).round()
}

/// Shows what never changes.
pub(super) fn prepare(show: &Show<'_>) {
    let shades = (0..SHADES).map(|step| {
        let [red, green, blue] = heat_at_night(step as f32 / (SHADES - 1) as f32);
        Color::from_rgb_u8(red, green, blue)
    });
    show.set_heat(model(shades));
    show.set_most_reach(FARTHEST as f32);
    show.set_least_steps(step(*LEAST.end()) as i32);
    show.set_most_shadows((SHADOWS.len() - 1) as f32);
}

/// Shows the settings.
pub(super) fn show_settings(
    front: NonSend<Front>,
    settings: Res<Settings>,
    pilot: Res<Pilot>,
    reading: Res<Reading>,
    land: Res<Land>,
) {
    let Some(window) = front.window() else {
        return;
    };
    let show = window.global::<Show>();
    let look = LOOKS.iter().position(|look| *look == settings.look);
    let detail = DETAILS.iter().position(|detail| *detail == settings.detail);
    let weather = WEATHERS.iter().position(|one| *one == settings.weather);
    let resolution = (RESOLUTIONS.iter()).position(|one| *one == settings.resolution);
    show.set_resolution(resolution.unwrap_or_default() as i32);
    let textures = TEXTURES.iter().position(|one| *one == settings.textures);
    show.set_textures(textures.unwrap_or_default() as i32);
    let shadows = SHADOWS.iter().position(|(one, _)| *one == settings.shadows);
    let shadows = shadows.unwrap_or_default();
    show.set_shadows(shadows as f32);
    show.set_shadows_text(SHADOWS[shadows].1.into());
    show.set_has_smooth_edges(settings.has_smooth_edges);
    show.set_has_animals(settings.has_animals);
    show.set_weather(weather.unwrap_or_default() as i32);
    show.set_has_mist(settings.has_mist);
    show.set_has_weather(land.weather().is_some());
    show.set_look(look.unwrap_or_default() as i32);
    show.set_detail(detail.unwrap_or_default() as i32);
    show.set_reach(settings.reach as f32);
    show.set_least(step(settings.least));
    show.set_least_text(about(settings.least).into());
    show.set_is_above(pilot.dimensions.is_flat());
    show.set_has_voxels(settings.has_voxels);
    show.set_has_people(settings.has_people);
    show.set_has_names(settings.has_names);
    show.set_has_trails(settings.has_trails);
    show.set_has_map(settings.has_map);
    show.set_cuts_trees(settings.cuts_trees);
    show.set_map_problem(reading.problem().into());
    show.set_is_steady(settings.is_steady);
    show.set_is_calm(settings.is_calm);
}

/// Writes the times next to the colors.
pub(super) fn show_legend(
    front: NonSend<Front>,
    built: Option<Res<Built>>,
    settings: Res<Settings>,
    pilot: Res<Pilot>,
) {
    let Some(window) = front.window() else {
        return;
    };
    let show = window.global::<Show>();
    let Some(built) = built.filter(|_| settings.has_voxels) else {
        show.set_coldest("".into());
        show.set_hottest("".into());
        return;
    };
    let look = match pilot.dimensions.is_flat() {
        true => Look::Flat,
        false => settings.look,
    };
    let [cold, hot] = built.ends(look);
    // Without any voxels, the colors stand for nothing.
    if cold <= 0.0 {
        show.set_coldest("No voxels for this choice".into());
        show.set_hottest("".into());
        return;
    }
    let [cold, hot] = [cold, hot].map(|level| about(density(level)));
    show.set_coldest(cold.into());
    let unit = if pilot.dimensions.is_flat() {
        "m\u{b2}"
    } else {
        "m\u{b3}"
    };
    show.set_hottest(format!("{hot} per {unit}").into());
}

/// Finds a round length that fits, as in the middle of the view.
pub(super) fn show_scale(
    front: NonSend<Front>,
    places: Option<Res<Places>>,
    settings: Res<Settings>,
    camera: Single<&Camera, With<View>>,
    middle: Res<Middle>,
) {
    let (Some(window), Some(_)) = (front.window(), places) else {
        return;
    };
    // Out of someone's eyes, everything is at another distance, and often nothing is in the middle.
    if settings.viewpoint == Viewpoint::Eyes {
        window.global::<Show>().set_scale_text("".into());
        return;
    }
    let Some(size) = camera.logical_viewport_size() else {
        return;
    };
    let height = height(&camera, middle.0);
    let long = |meters: f32| meters / height * size.y;
    let (shortest, longest) = (SCALE.0, SCALE.1 * size.x);
    let meters = SCALES
        .into_iter()
        .find(|meters| (shortest..=longest).contains(&long(*meters)));
    let show = window.global::<Show>();
    if let Some(meters) = meters {
        show.set_scale_width(long(meters));
    }
    let text = meters.map(|meters| format!("{meters:.0} m").into());
    show.set_scale_text(text.unwrap_or_default());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_step_of_the_slider_has_its_own_time() {
        let last = step(*LEAST.end()) as i32;
        let times: Vec<f32> = (0..=last).map(least).collect();
        assert!(times.is_sorted_by(|a, b| a < b), "{times:?}");
        assert_eq!(
            (times[0], times[last as usize]),
            (*LEAST.start(), *LEAST.end())
        );
        for (at, time) in (0..).zip(times) {
            assert_eq!(step(time) as i32, at);
        }
        let start = Settings::default().least;
        assert!((least(step(start) as i32) - start).abs() < 1e-4);
    }
}
