//! Turns bumps in textures into directions in the world.

/// Returns a direction on a surface in the world (`TransformNormal`).
///
/// `tangent` is where the texture goes to the right, and says on which side of that it goes down.
fn bent(bump: vec3<f32>, normal: vec3<f32>, tangent: vec4<f32>) -> vec3<f32> {
    let right = normalize(tangent.xyz - normal * dot(tangent.xyz, normal));
    let down = cross(normal, right) * tangent.w;
    // Textures have their green pointing up, but go down.
    return normalize(bump.x * right - bump.y * down + bump.z * normal);
}
