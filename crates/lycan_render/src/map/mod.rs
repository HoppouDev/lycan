//! Draws the map of the game, which has a camera and a picture of its own.
//!
//! `layer.rs` keeps the last picture of it, because the map only moves while its view is live.

pub(crate) mod blur;
pub(crate) mod camera;
pub(crate) mod cascades;
pub(crate) mod characters;
pub(crate) mod contact;
pub(crate) mod dew;
mod forms;
pub(crate) mod haze;
mod heights;
pub(crate) mod land;
pub(crate) mod light;
pub(crate) mod line;
pub(crate) mod materials;
pub(crate) mod objects;
mod outlines;
mod particles;
pub(crate) mod prints;
pub(crate) mod probes;
pub(crate) mod ready;
pub(crate) mod repaint;
#[cfg(any(test, feature = "samples"))]
mod samples;
pub(crate) mod shadows;
pub(crate) mod skeleton;
pub(crate) mod sprites;
pub(crate) mod things;

use bevy::camera::CameraUpdateSystems;
use bevy::camera::visibility::VisibilitySystems;
use bevy::light::SimulationLightSystems;
use bevy::prelude::*;
use bevy_hanabi::{EffectSystems, HanabiPlugin};
use lycan_map::Change;

use self::cascades::Shadows;
use self::characters::Cast;
use self::dew::Touched;
use self::land::Land;
use self::materials::face::Face;
use self::materials::glass::Glass;
use self::materials::ground::Painted;
use self::materials::surface::Surface;
use self::materials::water::Water;
use self::materials::wings::Wings;
use self::objects::Objects;
use self::particles::rain;
use self::shadows::Casters;
use self::sprites::clouds::{self, Cover};
use self::sprites::effects::Effects;

/// Keeps the map apart from everything that the other cameras draw.
const MAP_LAYER: usize = 2;

/// Is how much of the map is shown.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Resource)]
pub enum Scenery {
    /// Shows nothing of it.
    Hidden,
    /// Leaves out trees and far scenery while the camera looks at the map from outside.
    #[default]
    Cut,
    /// Shows everything.
    Whole,
}

/// Is the weather that the map shows. Maps without any ignore it.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Resource)]
pub struct CurrentWeather(pub Change);

/// Says whether the map shows mist, which the game leaves out without volumetric fog.
#[derive(Clone, Copy, Debug, Default, PartialEq, Resource)]
pub struct HasMist(pub bool);

/// Are the steps in which the map gets into the picture.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, SystemSet)]
pub enum MapSystems {
    /// Puts a new map into the world.
    Place,
    /// Lets the cameras for the map see the same as their parents.
    Aim,
    /// Turns off the cameras whose picture would stay the same.
    Rest,
}

/// Adds everything that shows maps.
#[derive(Debug)]
pub(crate) struct MapPlugin;

impl Plugin for MapPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            MaterialPlugin::<Painted>::default(),
            MaterialPlugin::<Water>::default(),
            MaterialPlugin::<Glass>::default(),
            MaterialPlugin::<Face>::default(),
            MaterialPlugin::<Wings>::default(),
            MaterialPlugin::<Surface>::default(),
            MaterialPlugin::<Cover>::default(),
            HanabiPlugin,
        ))
        .init_resource::<Land>()
        .init_resource::<Objects>()
        .init_resource::<Cast>()
        .init_resource::<Effects>()
        .init_resource::<Touched>()
        .init_resource::<Casters>()
        .init_resource::<Shadows>()
        .init_resource::<Scenery>()
        .init_resource::<CurrentWeather>()
        .init_resource::<HasMist>()
        .configure_sets(
            PostUpdate,
            (
                // The camera of a new picture only exists after everything else.
                MapSystems::Aim
                    .before(CameraUpdateSystems)
                    .before(VisibilitySystems::VisibilityPropagate),
                // Only cameras that are on by then get shadows.
                MapSystems::Rest
                    .after(MapSystems::Aim)
                    .after(TransformSystems::Propagate)
                    .before(SimulationLightSystems::UpdateDirectionalLightCascades)
                    .before(VisibilitySystems::CheckVisibility),
            ),
        )
        .add_systems(
            Startup,
            (
                light::create,
                probes::prepare,
                haze::prepare,
                contact::create,
                prints::prepare,
                particles::follow::stop_clock,
            ),
        )
        .add_systems(
            Update,
            (
                land::place,
                objects::follow,
                objects::carry,
                outlines::draw,
                characters::dress,
                characters::look,
                things::show,
                line::draw,
                particles::create,
                particles::follow::follow,
                prints::draw,
                repaint::repaint,
            )
                .chain()
                .in_set(MapSystems::Place),
        )
        .add_systems(
            PostUpdate,
            (
                (camera::aim, haze::follow, clouds::follow, rain::follow)
                    .chain()
                    .in_set(MapSystems::Aim),
                rain::fill.after(EffectSystems::TickSpawners),
                contact::grow.after(MapSystems::Aim),
                camera::rest.in_set(MapSystems::Rest),
                (skeleton::publish, characters::notice)
                    .chain()
                    .after(TransformSystems::Propagate),
                forms::simplify.after(TransformSystems::Propagate),
                (light::shine, dew::follow)
                    .before(TransformSystems::Propagate)
                    .before(VisibilitySystems::VisibilityPropagate),
                light::choose
                    .after(MapSystems::Aim)
                    .before(SimulationLightSystems::UpdateDirectionalLightCascades),
                light::begin
                    .after(SimulationLightSystems::UpdateDirectionalLightCascades)
                    .before(SimulationLightSystems::UpdateLightFrusta),
            ),
        );
    }
}
