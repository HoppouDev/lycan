//! Tells how bright flat pictures in the air are.

import bevy_pbr::render::mesh_view_bindings::{lights, view};
import lycan_render::map::shadow::sun_in;

/// Returns the light that falls on something from all sides.
fn light_at(place: vec3<f32>) -> vec3<f32> {
    var light = lights.ambient_color.rgb;
    if lights.n_directional_lights > 0u {
        let ahead = (view.view_from_world * vec4<f32>(place, 1.0)).z;
        light += lights.directional_lights[0].color.rgb * sun_in(place, ahead);
    }
    return light;
}
