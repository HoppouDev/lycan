//! Tells how bright flat pictures in the air are.

import bevy_pbr::render::mesh_view_bindings::{lights, view};
import bevy_pbr::render::shadows::fetch_directional_shadow;

/// Returns the light that falls on something from all sides.
fn light_at(place: vec3<f32>, pixel: vec2<f32>) -> vec3<f32> {
    var light = lights.ambient_color.rgb;
    if lights.n_directional_lights > 0u {
        let ahead = (view.view_from_world * vec4<f32>(place, 1.0)).z;
        light += lights.directional_lights[0].color.rgb
            * fetch_directional_shadow(0u, vec4<f32>(place, 1.0), vec3<f32>(0.0, 1.0, 0.0), ahead, pixel);
    }
    return light;
}
