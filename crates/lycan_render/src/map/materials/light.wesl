//! Lights surfaces of the map like the game does.
//!
//! This is `lighting.slangh` of the game for a sun and a sky, whose light is the same from all sides.
//! The light of the game falls off more softly than that of Bevy, and has no π in it.

@if(ENVIRONMENT_MAP && MULTIPLE_LIGHT_PROBES_IN_ARRAY)
import lycan_render::map::materials::probes::reflection;
import bevy_pbr::render::{
    mesh_view_bindings::{lights, view},
    pbr_functions::calculate_view,
    pbr_lighting::{EnvBRDFApprox, F_AB},
    shadows::fetch_directional_shadow,
};
import lycan_render::map::materials::contact::sun_past_contact;

/// Is a place on a surface that light falls on.
struct Surface {
    place: vec4<f32>,
    /// Is where it is in the picture.
    pixel: vec2<f32>,
    /// Points away from the mesh, without any bumps.
    level: vec3<f32>,
    /// Points away from the surface.
    normal: vec3<f32>,
    color: vec3<f32>,
    roughness: f32,
    /// Is how much it reflects like metal.
    metalness: f32,
    /// Is how much light of the sky arrives in dark corners.
    shade: f32,
    /// Is how much dark corners also keep the light of the sun away, from 0 to 1.
    sun_shade: f32,
    /// Is the same for the sun that the surface reflects.
    shine_shade: f32,
    /// Is the brightest light that falls on it, and the brightest it can look.
    brightest: f32,
    /// Is whether it is in the depth of the picture, which nothing is that light goes through.
    is_solid: bool,
}

/// Is how much a surface that is no metal reflects from straight ahead.
const REFLECTED: f32 = 0.04;
/// Is brighter than anything that the picture can show.
const ANY_BRIGHTNESS: f32 = 1e4;

/// Returns a rough surface in the light, whose other values can be changed afterwards.
fn rough(place: vec4<f32>, pixel: vec2<f32>, normal: vec3<f32>, color: vec3<f32>) -> Surface {
    return Surface(place, pixel, normal, normal, color, 1.0, 0.0, 1.0, 0.0, 1.0, ANY_BRIGHTNESS, false);
}

/// Returns the direction to the camera.
fn to_camera(place: vec4<f32>) -> vec3<f32> {
    return calculate_view(place, view.clip_from_view[3].w == 1.0);
}

/// Returns how rough a surface looks, because bumps that are smaller than a pixel blur what it reflects.
fn blurred(roughness: f32, normal: vec3<f32>) -> f32 {
    let right = dpdx(normal);
    let down = dpdy(normal);
    let bend = saturate(max(dot(right, right), dot(down, down)));
    return max(roughness, pow(bend, 0.333));
}

/// Returns how much light arrives in dark corners after it bounced off a color (`CalculateDiffuseAmbientOcclusion`).
fn bounced(shade: f32, color: vec3<f32>) -> vec3<f32> {
    let a = 2.0404 * color - 0.3324;
    let b = -4.7951 * color + 0.6417;
    let c = 2.7552 * color + 0.6903;
    return max(vec3<f32>(shade), ((shade * a + b) * shade + c) * shade);
}

/// Returns how much light of the sun a surface reflects to the camera (`ComputeGGXBRDF`).
fn glint(normal: vec3<f32>, to_sun: vec3<f32>, to_eye: vec3<f32>, roughness: f32) -> f32 {
    let toward_sun = max(dot(normal, to_sun), 0.0);
    let toward_eye = max(dot(normal, to_eye), 0.0);
    let toward_half = dot(normal, normalize(to_sun + to_eye));
    let sharp = pow(roughness, 4.0);
    let spread = toward_half * toward_half * (sharp - 1.0) + 1.0;
    let k = (roughness + 1.0) * (roughness + 1.0) / 8.0;
    let hidden = 4.0 * mix(k, 1.0, toward_sun) * mix(k, 1.0, toward_eye);
    return toward_sun * sharp / (max(spread * spread, 1e-30) * hidden);
}

/// Is the light on a surface before its color counts, and what the surface reflects.
struct Light {
    sun: vec3<f32>,
    around: vec3<f32>,
    shine: vec3<f32>,
}

/// Returns the light on a surface that the camera sees.
fn light_on(surface: Surface) -> Light {
    let to_eye = to_camera(surface.place);
    let roughness = blurred(surface.roughness, surface.normal);
    let reflected = mix(vec3<f32>(REFLECTED), surface.color, surface.metalness);
    let corners = bounced(surface.shade, surface.color * (1.0 - surface.metalness));
    var light = Light(vec3<f32>(0.0), lights.ambient_color.rgb * corners, vec3<f32>(0.0));
    if lights.n_directional_lights > 0u {
        let to_sun = lights.directional_lights[0].direction_to_light;
        let toward_sun = max(dot(surface.normal, to_sun), 0.0);
        if toward_sun > 0.0 {
            let ahead = (view.view_from_world * surface.place).z;
            var arriving =
                fetch_directional_shadow(0u, surface.place, surface.level, ahead, surface.pixel);
            // The second sun only has the shadows of characters.
            if arriving > 0.0 && lights.n_directional_lights > 1u {
                arriving *=
                    fetch_directional_shadow(1u, surface.place, surface.level, ahead, surface.pixel);
            }
            if surface.is_solid && arriving > 0.0 {
                arriving *= sun_past_contact(surface.pixel, to_sun);
            }
            let sun = lights.directional_lights[0].color.rgb * arriving;
            let power = (1.0 - roughness) * 0.8 + 0.6;
            light.sun = sun * pow(toward_sun, power) * (power + 1.0) * 0.5
                * mix(vec3<f32>(1.0), corners, surface.sun_shade);
            let edge = pow(1.0 - max(dot(to_sun, normalize(to_sun + to_eye)), 0.0), 5.0);
            light.shine = sun * mix(reflected, vec3<f32>(1.0), edge)
                * glint(surface.normal, to_sun, to_eye, roughness)
                * mix(1.0, surface.shade, surface.shine_shade);
        }
    }
    // Other cards only have one picture, which is black.
    @if(ENVIRONMENT_MAP && MULTIPLE_LIGHT_PROBES_IN_ARRAY) {
        let toward_eye = max(dot(surface.normal, to_eye), 0.0);
        light.shine += EnvBRDFApprox(reflected, F_AB(roughness, toward_eye)) * surface.shade
            * reflection(surface.place.xyz, surface.normal, to_eye, roughness);
    }
    return light;
}

/// Returns what a surface reflects if a mask says where, which has a strength and a power.
fn masked(shine: vec3<f32>, mask: f32, strength: f32, power: f32) -> vec3<f32> {
    return pow(saturate(shine * mask * strength), vec3<f32>(power));
}

/// Returns how a surface looks in this light.
fn shown(surface: Surface, light: Light) -> vec3<f32> {
    let own = surface.color * (1.0 - surface.metalness);
    let most = vec3<f32>(surface.brightest);
    return min(min(light.sun + light.around, most) * own + light.shine, most);
}

/// Returns the light that comes from a surface to the camera.
fn lit(surface: Surface) -> vec3<f32> {
    return shown(surface, light_on(surface));
}
