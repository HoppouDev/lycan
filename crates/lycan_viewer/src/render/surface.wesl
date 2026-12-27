//! Draws everything on the map but its ground and its water.

@if(PREPASS_PIPELINE)
import bevy_pbr::prepass::io::VertexOutput;
@if(PREPASS_PIPELINE && PREPASS_FRAGMENT)
import bevy_pbr::prepass::io::FragmentOutput;
@if(!PREPASS_PIPELINE)
import bevy_pbr::render::forward_io::{FragmentOutput, VertexOutput};
@if(!PREPASS_PIPELINE)
import lycan_viewer::render::light::{lit, rough};

/// Has the same fields as `Look` in `surface.rs`, which explains them.
struct Look {
    color: vec4<f32>,
    least: f32,
    shine: f32,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> look: Look;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var repeating: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var colors: texture_2d<f32>;

/// Returns the color of a place, and leaves out those that are not covered.
fn painted(in: VertexOutput) -> vec4<f32> {
    let color = textureSample(colors, repeating, in.uv);
    if color.a < look.least {
        discard;
    }
    return color;
}

/// Leaves holes in the depth and in shadows as well.
@if(PREPASS_PIPELINE && PREPASS_FRAGMENT)
@fragment
fn fragment(in: VertexOutput) -> FragmentOutput {
    painted(in);
    var out: FragmentOutput;
    @if(UNCLIPPED_DEPTH_ORTHO_EMULATION)
    out.frag_depth = in.unclipped_depth;
    return out;
}

@if(PREPASS_PIPELINE && !PREPASS_FRAGMENT)
@fragment
fn fragment(in: VertexOutput) {
    painted(in);
}

@if(!PREPASS_PIPELINE)
@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var color = painted(in) * look.color;
    @if(VERTEX_COLORS)
    color *= in.color;
    let normal = normalize(in.world_normal) * select(-1.0, 1.0, is_front);
    var surface = rough(in.world_position, in.position.xy, normal, color.rgb);
    surface.shine = look.shine;
    return FragmentOutput(vec4<f32>(lit(surface), look.color.a));
}
