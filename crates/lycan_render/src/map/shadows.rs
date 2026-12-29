//! Keeps the shadows of the map and of the characters from frame to frame, until what throws them changes.

use bevy::pbr::{LightEntity, ShadowView, ViewLightEntities, ViewShadowBindings};
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::camera::SortedCameras;
use bevy::render::extract_component::ExtractComponent;
use bevy::render::render_resource::{PipelineCache, TextureId};
use bevy::render::view::ExtractedView;

use super::camera::MapView;

/// Changes whenever something else throws shadows in the light of a sun.
#[derive(Clone, Component, Copy, Debug, Default, ExtractComponent, PartialEq)]
#[extract_app(RenderApp)]
pub(crate) struct Version(pub(super) u32);

/// Has what the shadows show that were drawn last, if they are complete.
#[derive(Debug, Default, Resource)]
pub(crate) struct Kept {
    picture: Option<TextureId>,
    /// Is what each layer of the picture shows, or nothing when it has to be drawn.
    layers: Vec<Option<Drawn>>,
}

/// Is everything that a layer of the shadows depends on.
#[derive(Debug, PartialEq)]
struct Drawn {
    sun: Entity,
    version: Version,
    clip: Option<Mat4>,
}

/// Leaves out all parts of the shadows that are in their picture already.
///
/// Bevy neither looks for what is in such a part nor draws it.
pub(crate) fn leave_out(
    mut kept: ResMut<Kept>,
    cameras: Res<SortedCameras>,
    mut views: Query<(&ViewShadowBindings, &mut ViewLightEntities), With<MapView>>,
    parts: Query<(&ExtractedView, &LightEntity), With<ShadowView>>,
    suns: Query<&Version>,
) {
    let kept = kept.as_mut();
    // Several cameras draw into the same picture, one after the other.
    for camera in &cameras.0 {
        let Ok((bindings, mut lights)) = views.get_mut(camera.entity) else {
            continue;
        };
        let picture = Some(bindings.directional_light_depth_texture.id());
        if kept.picture != picture {
            kept.picture = picture;
            kept.layers.clear();
        }
        let count = kept.layers.len().max(lights.lights.len());
        kept.layers.resize_with(count, || None);
        let mut layers = kept.layers.iter_mut();
        lights.lights.retain(|part| {
            let new = parts.get(*part).ok().and_then(|(view, light)| {
                let LightEntity::Directional { light_entity, .. } = light else {
                    return None;
                };
                Some(Drawn {
                    sun: *light_entity,
                    version: *suns.get(*light_entity).ok()?,
                    clip: view.clip_from_world,
                })
            });
            let Some(layer) = layers.next() else {
                return true;
            };
            let is_same = new.is_some() && *layer == new;
            *layer = new;
            !is_same
        });
    }
}

/// Forgets shadows from which something may be missing, because its shader is not ready yet.
pub(crate) fn check(mut kept: ResMut<Kept>, pipelines: Res<PipelineCache>) {
    if pipelines.waiting_pipelines().next().is_some() {
        kept.layers.clear();
    }
}
