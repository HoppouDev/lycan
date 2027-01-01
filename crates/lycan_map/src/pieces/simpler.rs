//! Makes simpler meshes of everything solid for when it is far away.

use crate::mesh::Mesh;
use crate::shape::Far;

/// Are how many inches the places of a simpler mesh can be off, and from how many inches on it is used.
///
/// That is less than a pixel from there on when the view is 1412 pixels high.
const FORMS: [(f32, f32); 2] = [(0.4, 670.0), (1.6, 2680.0)];
/// Is how many triangles a mesh needs, because each form of a copy also takes some time.
const MANY: usize = 1500;

/// Returns simpler forms of a mesh that has many triangles.
pub(crate) fn simpler(mesh: &Mesh) -> Vec<Far> {
    if mesh.len() < MANY {
        return Vec::new();
    }
    let mut last = mesh.len();
    let forms = FORMS.into_iter().filter_map(|(error, from)| {
        let mesh = mesh.simpler_within(error)?;
        // A second form is only worth it with far fewer triangles than the first.
        let is_simpler = mesh.len() * 2 < last;
        is_simpler.then(|| {
            last = mesh.len();
            Far { mesh, from }
        })
    });
    forms.collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::tests::tube;

    #[test]
    fn only_detailed_meshes_get_simpler_forms() {
        assert_eq!(simpler(&tube(20, 100.0, 50.0)), []);
        let round = tube(3000, 100.0, 50.0);
        let far = simpler(&round);
        assert!(!far.is_empty());
        assert!(far.iter().all(|far| far.mesh.len() * 2 < round.len()));
        assert!(far.is_sorted_by_key(|far| far.from as u32));
    }
}
