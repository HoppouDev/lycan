//! Keeps the shadows from frame to frame, until the map changes or characters move.

use std::sync::Arc;

use bevy::light::ShadowFilteringMethod;
use bevy::pbr::{ShadowView, ViewLightEntities, ViewShadowBindings};
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::camera::ExtractedCamera;
use bevy::render::extract_resource::ExtractResource;
use bevy::render::render_resource::{PipelineCache, TextureId};
use bevy::render::sync_world::MainEntity;
use bevy::render::view::ExtractedView;

use super::camera::{Backdrop, MapView};

/// Is how far a bone can move in pixels of the shadows before they have to be drawn again.
const SEEN: f32 = 0.5;

/// Has all of the characters that their shadows depend on.
#[derive(Clone, Debug, Default, ExtractResource, Resource)]
#[extract_app(RenderApp)]
pub(crate) struct Casters {
    /// Changes whenever some came, dressed, hid or left.
    pub(super) looks: u32,
    /// Changes whenever any of their bones moved.
    pub(super) moves: u32,
    /// Is where all bones are that can be seen.
    pub(super) bones: Arc<[Vec3]>,
}

/// Has what the shadows show that were drawn last, if they are complete.
#[derive(Debug, Default, Resource)]
pub(crate) struct Kept(Option<Drawn>);

/// Is everything that the shadows depend on.
#[derive(Debug)]
struct Drawn {
    picture: TextureId,
    /// Are the versions of the map and of the characters.
    versions: [u32; 2],
    parts: Vec<Part>,
}

/// Is what a part of the picture shows.
#[derive(Debug)]
struct Part {
    clip: Mat4,
    /// Changes with every movement in the sharpest part, where plants sway meanwhile.
    moves: u32,
    /// Is where all bones were when it was drawn.
    bones: Arc<[Vec3]>,
}

impl Part {
    /// Returns whether a new part would look the same, which has so many pixels on each side.
    fn is_like(&self, new: &Part, side: f32) -> bool {
        let clip = self.clip;
        (clip, self.moves) == (new.clip, new.moves)
            && self.bones.iter().zip(&*new.bones).all(|(old, new)| {
                let [old, new] = [old, new].map(|bone| clip.transform_point3(*bone));
                // A part shows nothing behind its end or before its begin, so no shadow is seen.
                let is_behind = old.z.max(new.z) < 0.0 || old.z.min(new.z) > 1.0;
                let [old, new] = [old, new].map(Vec3::xy);
                let is_outside = old.abs().min(new.abs()).max_element() > 1.0;
                is_behind || is_outside || old.distance(new) * side / 2.0 < SEEN
            })
    }
}

/// Leaves out all parts of the shadows that are in their picture already.
///
/// Bevy neither looks for what is in such a part nor draws it.
pub(crate) fn leave_out(
    mut kept: ResMut<Kept>,
    casters: Res<Casters>,
    backdrops: Query<&Backdrop>,
    mut views: Query<
        (
            &MainEntity,
            &ViewShadowBindings,
            &mut ViewLightEntities,
            Option<&ShadowFilteringMethod>,
        ),
        (With<MapView>, With<ExtractedCamera>),
    >,
    parts: Query<&ExtractedView, With<ShadowView>>,
) {
    if views.is_empty() {
        return;
    }
    let last = kept.0.take();
    // Several views draw into the same picture, one after the other.
    let Ok((camera, bindings, mut lights, filter)) = views.single_mut() else {
        return;
    };
    // Plants throw no shadow at the lowest level, so nothing sways in any part.
    let sways = filter != Some(&ShadowFilteringMethod::Hardware2x2);
    let is_behind = |backdrop: &&Backdrop| backdrop.camera == camera.id();
    let mut new = Drawn {
        picture: bindings.directional_light_depth_texture.id(),
        versions: [
            (backdrops.iter().find(is_behind)).map_or(0, |backdrop| backdrop.version),
            casters.looks,
        ],
        parts: parts
            .iter_many(&lights.lights)
            .flatten()
            .enumerate()
            .map(|(index, part)| Part {
                clip: part.clip_from_world.unwrap_or_default(),
                moves: if index == 0 && sways {
                    casters.moves
                } else {
                    0
                },
                bones: Arc::clone(&casters.bones),
            })
            .collect(),
    };
    if let Some(last) = last
        && (last.picture, last.versions) == (new.picture, new.versions)
        && last.parts.len() == new.parts.len()
        && lights.lights.len() == new.parts.len()
    {
        let side = bindings.directional_light_depth_texture.width() as f32;
        let mut old = last.parts.into_iter();
        let mut parts = new.parts.iter_mut();
        lights.lights.retain(|_| {
            let (Some(old), Some(new)) = (old.next(), parts.next()) else {
                return true;
            };
            let is_same = old.is_like(new, side);
            if is_same {
                *new = old;
            }
            !is_same
        });
    }
    kept.0 = Some(new);
}

/// Forgets shadows from which something may be missing, because its shader is not ready yet.
pub(crate) fn check(mut kept: ResMut<Kept>, pipelines: Res<PipelineCache>) {
    if pipelines.waiting_pipelines().next().is_some() {
        kept.0 = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_stays_until_a_bone_in_it_moves_far_enough_to_see() {
        // This is 20 m wide and 10 m deep, and its depth ends at the ground.
        let clip = Mat4::from_cols(Vec4::X / 10.0, Vec4::Y / 10.0, Vec4::Z / 10.0, Vec4::W);
        let part = |bone: Vec3| Part {
            clip,
            moves: 0,
            bones: [Vec3::Z, bone].into(),
        };
        // Its pixels are 0.2 m wide.
        let stays = |from, way| part(from).is_like(&part(from + way), 100.0);
        assert!(stays(Vec3::Z, Vec3::X * 0.09));
        assert!(!stays(Vec3::Z, Vec3::X * 0.11));
        assert!(!stays(Vec3::X * 9.0, Vec3::X * 2.0), "it leaves the part");
        for hidden in [Vec3::X * 11.0, Vec3::NEG_Z, Vec3::Z * 11.0] {
            assert!(stays(hidden, Vec3::Y));
        }
        let old = part(Vec3::Z);
        let others = [
            Part {
                clip: Mat4::IDENTITY,
                ..part(Vec3::Z)
            },
            Part {
                moves: 1,
                ..part(Vec3::Z)
            },
        ];
        assert!(others.iter().all(|other| !old.is_like(other, 100.0)));
    }
}
