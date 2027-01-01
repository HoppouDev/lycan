//! Shows characters with fewer triangles when they are small in the view.

use bevy::prelude::*;

use super::camera::MapView;
use super::characters::{Character, Rig};

/// Are the same mesh with fewer and fewer triangles.
#[derive(Clone, Component, Debug)]
pub(super) struct Forms(pub(super) Vec<Handle<Mesh>>);

impl Forms {
    /// Returns a form, or the simplest one if there are not that many.
    pub(super) fn get(&self, form: usize) -> &Handle<Mesh> {
        &self.0[form.min(self.0.len() - 1)]
    }
}

/// Are how many triangles simpler forms keep, and how far off they can be, both as shares.
pub(super) const FORMS: [(f32, f32); 2] = [(0.25, 0.01), (0.05, 0.04)];
/// Are how many meters of the world half of the view shows at a character from which on they have these forms.
///
/// With the usual view and a wide screen, that is at 10 m and at 40 m.
const SMALL: [f32; 2] = [5.6, 22.5];
/// Is how much nearer a character has to get again, so that forms don't flicker.
const SLACK: f32 = 0.9;

/// Returns the form for someone where half of the view shows this many meters.
fn form_at(tall: f32, last: usize) -> usize {
    let forms = SMALL.iter().enumerate();
    let is_small =
        |(form, from): &(usize, &f32)| tall > **from * if last > *form { SLACK } else { 1.0 };
    forms.take_while(is_small).count()
}

/// Gives characters that are small in all views simpler meshes.
pub(super) fn simplify(
    views: Query<(&GlobalTransform, &MapView)>,
    mut characters: Query<(&GlobalTransform, &mut Rig), With<Character>>,
    mut parts: Query<(&mut Mesh3d, &Forms)>,
) {
    for (place, mut rig) in &mut characters {
        let tall = views.iter().map(|(view, map)| {
            // Without perspective, everything is as large from anywhere.
            let away = match map.has_perspective() {
                true => view.translation().distance(place.translation()),
                false => 1.0,
            };
            away / map.clip.y_axis.y.max(1e-6)
        });
        let form = form_at(tall.fold(f32::INFINITY, f32::min), rig.form);
        if form == rig.form {
            continue;
        }
        rig.bypass_change_detection().form = form;
        for part in &rig.worn {
            if let Ok((mut mesh, forms)) = parts.get_mut(*part) {
                mesh.0 = forms.get(form).clone();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forms_get_simpler_with_distance_and_do_not_flicker() {
        let forms = |talls: &[f32]| -> Vec<usize> {
            let forms = talls.iter().scan(0, |last, tall| {
                *last = form_at(*tall, *last);
                Some(*last)
            });
            forms.collect()
        };
        assert_eq!(forms(&[1.0, 6.0, 30.0, 6.0, 1.0]), [0, 1, 2, 1, 0]);
        // Someone who walks to and fro at a border keeps what they have.
        assert_eq!(forms(&[5.5, 5.7, 5.5, 5.7, 5.5]), [0, 1, 1, 1, 1]);
        assert_eq!(forms(&[1000.0]), [2]);
    }
}
