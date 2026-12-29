//! Shows how much time each column of voxels has in all, for a view from above.

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;
import lycan_render::map::materials::grade::LEAST_MARK;
import lycan_render::voxels::picture::{backdrop, figures, layer, map, on_backdrop, on_map, over_map};
import lycan_render::voxels::rays::{MOST_STEPS, PAST, Sight, first_share, next, sight_aside};
import lycan_render::voxels::volume::{color_of, level_in, rays};

/// Is how much more than the least level a column needs to hide what is behind it.
const EDGE: f32 = 0.05;

/// Returns the seconds for a square meter in the whole column that a ray goes through.
fn column(sight: Sight) -> f32 {
    let ray = sight.ray;
    let first = sight.start + rays.step * first_share();
    var seconds = 0.0;
    var step = 0.0;
    var at = first;
    for (var i = 0u; i < MOST_STEPS; i++) {
        let stop = next(ray, at, sight.end, 0.0);
        if stop.brick.highest == 0.0 {
            break;
        }
        step = max(step, ceil((stop.start - first) / rays.step - 0.001));
        for (at = first + step * rays.step; at < stop.end; at = first + step * rays.step) {
            let level = level_in(stop.brick, ray.origin + ray.direction * at);
            if level > 0.0 {
                seconds += rays.scale.x * exp2(level * rays.scale.y);
            }
            step += 1.0;
        }
        at = max(at, stop.end + PAST);
    }
    return seconds * rays.step * rays.voxel;
}

/// Draws the time of whole columns into the layer, for a view from above.
@fragment
fn flat(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let seconds = column(sight_aside(in.position.xy));
    // Nothing is left of a column without any time, whose logarithm would be infinite.
    let level = log2(max(seconds, 1e-9) / rays.scale.x) / rays.scale.y;
    let cover = saturate((level - rays.least) / EDGE);
    return vec4<f32>(color_of(level), 1.0) * cover;
}

/// Shows the columns behind figures, who stand on them like on a map.
@fragment
fn show_flat(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(in.position.xy);
    if textureLoad(figures, pixel, 0) > 0.0 {
        discard;
    }
    if textureLoad(map, on_map(pixel), 0).a >= LEAST_MARK {
        return textureLoad(backdrop, on_backdrop(pixel), 0);
    }
    return over_map(textureLoad(layer, pixel, 0), pixel);
}
