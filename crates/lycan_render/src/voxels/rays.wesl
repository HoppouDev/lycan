//! Sends rays through the voxels, which jump over everything that is empty.

import lycan_render::voxels::volume::{Brick, EMPTY, SIDE, index, nodes, rays, unpack, view};

/// Is how far behind a wall a ray goes on, so that rounding can't hold it there.
const PAST: f32 = 0.01;
/// Ends rays that would go on forever because of rounding.
const MOST_STEPS: u32 = 2000u;

/// Is how many bits tell how far a box of empty bricks reaches in a direction, and a box of blocks.
const BRICK_BITS: u32 = 4u;
const BLOCK_BITS: u32 = 5u;

struct Ray {
    origin: vec3<f32>,
    direction: vec3<f32>,
    /// Is 1 divided by the direction.
    inverse: vec3<f32>,
}

fn ray(origin: vec3<f32>, direction: vec3<f32>) -> Ray {
    // Without this, the inverse of zero would be infinite.
    let safe = select(direction, vec3<f32>(1e-5), abs(direction) < vec3<f32>(1e-5));
    return Ray(origin, safe, 1.0 / safe);
}

/// Returns where a ray leaves a box.
fn leave(ray: Ray, low: vec3<f32>, high: vec3<f32>) -> f32 {
    let walls = (select(low, high, ray.direction > vec3<f32>(0.0)) - ray.origin) * ray.inverse;
    return min(walls.x, min(walls.y, walls.z));
}

/// Unpacks how far an empty box reaches in three directions, with this many bits for each.
fn reach(packed: u32, bits: u32) -> vec3<f32> {
    return vec3<f32>(vec3<u32>(packed, packed >> bits, packed >> (2u * bits)) & vec3<u32>((1u << bits) - 1u));
}

/// Returns where a ray is in the volume, which is nowhere when the end comes first.
fn range(ray: Ray) -> vec2<f32> {
    let size = vec3<f32>(rays.blocks) * SIDE * SIDE;
    let a = -ray.origin * ray.inverse;
    let b = (size - ray.origin) * ray.inverse;
    let near = min(a, b);
    let far = max(a, b);
    return vec2<f32>(
        max(max(near.x, max(near.y, near.z)), 0.0),
        min(far.x, min(far.y, far.z)) - PAST,
    );
}

/// Is the next brick on the way of a ray in which something can be seen.
struct Stop {
    /// Has no highest level when there is none left.
    brick: Brick,
    /// Is where the ray is in it, and where it leaves it.
    start: f32,
    end: f32,
}

/// Goes on to the next brick from `start` on.
///
/// Around each empty place, the nodes tell how large the box is in which there is nothing, so that the
/// ray can leave all of it at once. Bricks in which everything is below `least` are left out.
fn next(ray: Ray, start: f32, end: f32, least: f32) -> Stop {
    let blocks = vec3<i32>(rays.blocks);
    var at = start;
    for (var i = 0u; i < MOST_STEPS && at < end; i++) {
        let place = vec3<i32>(floor((ray.origin + ray.direction * at) / SIDE));
        let block = clamp(place >> vec3<u32>(3u), vec3<i32>(0), blocks - 1);
        let node = nodes[index(block, blocks)];
        // Is the empty box around the block or the brick, and the side of one of those.
        var middle = vec3<f32>(block);
        var gap = node & ~EMPTY;
        var bits = BLOCK_BITS;
        var side = SIDE * SIDE;
        if node < EMPTY {
            let entry = nodes[node + index(place & vec3<i32>(7), vec3<i32>(8))];
            middle = vec3<f32>(place);
            let brick = unpack(entry, middle * SIDE);
            if brick.highest > least {
                let out = leave(ray, brick.low, brick.low + SIDE);
                return Stop(brick, at, min(max(out, at), end));
            }
            gap = select(0u, entry, brick.highest == 0.0);
            bits = BRICK_BITS;
            side = SIDE;
        }
        let low = middle - reach(gap, bits);
        let high = middle + 1.0 + reach(gap >> (3u * bits), bits);
        let far = leave(ray, low * side, high * side);
        at = max(far, at) + PAST;
    }
    return Stop(unpack(0u, vec3<f32>(0.0)), end, end);
}

/// Is a ray from the camera.
struct Sight {
    ray: Ray,
    /// Is how far it goes away from the camera with each voxel, in meters.
    away: f32,
    start: f32,
    end: f32,
}

/// Returns the ray for a place on the screen, which goes from 0 to 1.
fn sight(uv: vec2<f32>) -> Sight {
    let screen = vec4<f32>(uv * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 1.0, 1.0);
    let clipped = view.view_from_clip * screen;
    let near = clipped.xyz / clipped.w;
    // Without perspective, all rays are parallel and start at the picture instead of the eye.
    let is_flat = view.clip_from_view[3][3] == 1.0;
    let direction = select(normalize(near), vec3<f32>(0.0, 0.0, -1.0), is_flat);
    let start = select(vec3<f32>(0.0), near, is_flat);
    let origin = (view.world_from_view * vec4<f32>(start, 1.0)).xyz;
    let world = (view.world_from_view * vec4<f32>(direction, 0.0)).xyz;
    let ray = ray((origin - rays.low) / rays.voxel, world);
    let away = -direction.z * rays.voxel;
    let inside = range(ray);
    return Sight(ray, away, inside.x, inside.y);
}

/// Returns the ray for a pixel of the layer in this frame.
fn sight_aside(pixel: vec2<f32>) -> Sight {
    return sight((pixel + rays.aside) / view.main_pass_viewport.zw);
}

/// Returns after which share of a step the rays of this frame look first.
fn first_share() -> f32 {
    // The golden ratio spreads the starts of all frames evenly over a step.
    return fract(0.5 + f32(rays.frame) * 0.618034);
}
