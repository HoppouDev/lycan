//! Draws the way that everyone took.

use std::ops::Range;

use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;

use crate::camera::Stir;
use crate::people::{Chosen, Crowd};
use crate::playback::{FRESH, Someone};
use crate::settings::Settings;
use crate::view::VIEW_LAYER;

/// Is the part of all trails that only changes from time to time, which stays on the graphics card.
#[derive(Debug, Resource)]
pub(crate) struct Past {
    lines: Handle<GizmoAsset>,
    /// Has what the lines show.
    trails: Vec<Vec<Vec3>>,
}

/// Returns the part of a trail that stays the same for a while.
fn past(trail: &[Vec3]) -> &[Vec3] {
    trail.get(FRESH..).unwrap_or_default()
}

/// Creates the lines for trails.
pub(crate) fn prepare(
    mut commands: Commands,
    mut gizmos: ResMut<GizmoConfigStore>,
    mut assets: ResMut<Assets<GizmoAsset>>,
) {
    let (config, _) = gizmos.config_mut::<DefaultGizmoConfigGroup>();
    config.line.width = 2.5;
    config.render_layers = RenderLayers::layer(VIEW_LAYER);
    let lines = assets.add(GizmoAsset::new());
    commands.spawn((
        Gizmo {
            handle: lines.clone(),
            line_config: config.line.clone(),
            depth_bias: config.depth_bias,
        },
        RenderLayers::layer(VIEW_LAYER),
    ));
    commands.insert_resource(Past {
        lines,
        trails: Vec::new(),
    });
}

/// Draws the way that everyone took, which fades into the past.
pub(crate) fn draw_trails(
    crowd: Res<Crowd>,
    chosen: Res<Chosen>,
    settings: Res<Settings>,
    mut kept: ResMut<Past>,
    mut assets: ResMut<Assets<GizmoAsset>>,
    mut stir: ResMut<Stir>,
    mut gizmos: Gizmos,
) {
    let line = |someone: &Someone, trail: &[Vec3], part: Range<usize>| {
        let color = chosen.color(someone.player);
        // Everyone else's trails must not hide the ones of the picked people.
        let is_picked = chosen.players().any(|player| player == someone.player);
        let strength = if is_picked { 1.0 } else { 0.35 };
        let last = trail.len().max(2) - 1;
        let places = trail[part.clone()].iter().zip(part);
        let places = places.map(|(place, index)| {
            let age = index as f32 / last as f32;
            // Feet are in the middle of the surface, which would hide the trail.
            (
                *place + Vec3::Y * 0.5,
                color.with_alpha(strength * (1.0 - age)),
            )
        });
        places.collect::<Vec<_>>()
    };
    let shown = match settings.has_trails {
        true => crowd.trails(),
        false => &[],
    };
    let trails = || crowd.people().iter().zip(shown);
    for (someone, trail) in trails() {
        gizmos.linestrip_gradient(line(someone, trail, 0..trail.len().min(FRESH + 1)));
    }
    let is_same = kept.trails.len() == shown.len()
        && (kept.trails.iter().zip(shown)).all(|(old, new)| old == past(new));
    if is_same && !chosen.is_changed() {
        return;
    }
    stir.0 = true;
    kept.trails = shown.iter().map(|trail| past(trail).to_vec()).collect();
    let Some(mut lines) = assets.get_mut(&kept.lines) else {
        return;
    };
    lines.clear();
    for (someone, trail) in trails().filter(|(_, trail)| trail.len() > FRESH) {
        lines.linestrip_gradient(line(someone, trail, FRESH..trail.len()));
    }
}
