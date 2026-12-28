//! Makes simpler meshes of fuzz for when it is far away.

use std::iter;

use crate::mesh::Mesh;
use crate::shape::Far;

/// Is from how many inches on half of the layers of fuzz are enough.
///
/// They are 1 cm apart, which is less than a pixel from 17 m on when the view is 1412 pixels high.
const THINNER: f32 = 670.0;
/// Is the least layers of fuzz, because rocks show through fewer where they reach into it.
const LEAST_LAYERS: usize = 8;

/// Returns meshes with half and a quarter of the layers of fuzz.
///
/// Corners have as red how far outside their layer is.
pub(crate) fn thinner(mesh: &Mesh) -> Vec<Far> {
    let colors = &mesh.corners().colors;
    if colors.is_empty() {
        return Vec::new();
    }
    let layer = |corner: u32| (colors[corner as usize].x * 255.0).round() as u32;
    let triangles = mesh.triangles();
    let mut layers: Vec<u32> = triangles.iter().map(|corners| layer(corners[0])).collect();
    layers.sort_unstable();
    layers.dedup();
    let counts = iter::successors(Some(layers.len() / 2), |count| Some(count / 2));
    let counts = counts.take_while(|count| *count >= LEAST_LAYERS);
    let from = iter::successors(Some(THINNER), |from| Some(from * 2.0));
    let less = |count: usize| {
        // The innermost and the outermost layer always stay.
        let kept: Vec<u32> = (0..count)
            .map(|i| layers[i * (layers.len() - 1) / (count - 1)])
            .collect();
        let triangles = triangles
            .iter()
            .filter(|corners| kept.contains(&layer(corners[0])));
        mesh.corners().part(triangles.flatten().copied())
    };
    let meshes = counts.map(less);
    meshes
        .zip(from)
        .map(|(mesh, from)| Far { mesh, from })
        .collect()
}

#[cfg(test)]
mod tests {
    use glam::Vec4;

    use super::*;
    use crate::mesh::tests::tube;

    #[test]
    fn fuzz_has_fewer_layers_far_away() {
        let mut fuzz = Mesh::default();
        for i in 0..32_u8 {
            let (mut corners, indices) = tube(4, 1.0, 1.0 + f32::from(i)).into_parts();
            corners.colors = vec![Vec4::splat(f32::from(i) / 31.0); corners.positions.len()];
            fuzz.append(&Mesh::new(corners, indices));
        }
        let far = thinner(&fuzz);
        let sizes: Vec<_> = far
            .iter()
            .map(|far| (far.mesh.len() / 8, far.from))
            .collect();
        assert_eq!(sizes, [(16, THINNER), (8, 2.0 * THINNER)]);
        for far in far {
            let reds = || far.mesh.corners().colors.iter().map(|color| color.x);
            assert_eq!(reds().fold(1.0, f32::min), 0.0);
            assert_eq!(reds().fold(0.0, f32::max), 1.0);
        }
        assert_eq!(thinner(&tube(4, 1.0, 1.0)), []);
    }
}
