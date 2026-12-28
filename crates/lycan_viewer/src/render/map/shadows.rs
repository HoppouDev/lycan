//! Keeps the shadows of the map from frame to frame, because nothing that throws one ever moves.

use bevy::pbr::{ShadowView, ViewLightEntities, ViewShadowBindings};
use bevy::prelude::*;
use bevy::render::camera::ExtractedCamera;
use bevy::render::render_resource::{PipelineCache, TextureId};
use bevy::render::sync_world::MainEntity;
use bevy::render::view::ExtractedView;

use super::camera::{Backdrop, MapView};

/// Has what the shadows show that were drawn last, if they are complete.
#[derive(Debug, Default, Resource)]
pub(crate) struct Kept(Option<Drawn>);

/// Is everything that the shadows depend on.
#[derive(Debug)]
struct Drawn {
    picture: TextureId,
    /// Is the version of the map.
    map: u32,
    /// Is what each part of the picture shows.
    parts: Vec<Mat4>,
}

/// Leaves out all parts of the shadows that are in their picture already.
///
/// Bevy neither looks for what is in such a part nor draws it.
pub(crate) fn leave_out(
    mut kept: ResMut<Kept>,
    backdrops: Query<&Backdrop>,
    mut views: Query<
        (&MainEntity, &ViewShadowBindings, &mut ViewLightEntities),
        (With<MapView>, With<ExtractedCamera>),
    >,
    parts: Query<&ExtractedView, With<ShadowView>>,
) {
    if views.is_empty() {
        return;
    }
    let last = kept.0.take();
    // Several views draw into the same picture, one after the other.
    let Ok((camera, bindings, mut lights)) = views.single_mut() else {
        return;
    };
    let is_behind = |backdrop: &&Backdrop| backdrop.camera == camera.id();
    let new = Drawn {
        picture: bindings.directional_light_depth_texture.id(),
        map: (backdrops.iter().find(is_behind)).map_or(0, |backdrop| backdrop.version),
        parts: parts
            .iter_many(&lights.lights)
            .flatten()
            .map(|part| part.clip_from_world.unwrap_or_default())
            .collect(),
    };
    if let Some(last) = last
        && (last.picture, last.map) == (new.picture, new.map)
        && last.parts.len() == new.parts.len()
        && lights.lights.len() == new.parts.len()
    {
        let mut is_same = last.parts.iter().zip(&new.parts).map(|(a, b)| a == b);
        lights.lights.retain(|_| is_same.next() != Some(true));
    }
    kept.0 = Some(new);
}

/// Forgets shadows from which something may be missing, because its shader is not ready yet.
pub(crate) fn check(mut kept: ResMut<Kept>, pipelines: Res<PipelineCache>) {
    if pipelines.waiting_pipelines().next().is_some() {
        kept.0 = None;
    }
}
