//! Finds shadows of what is too thin or too close for the shadows of the sun.
//!
//! This is `bend_sss_gpu.slangh` of the game, copyright 2023 Sony Interactive Entertainment, in another language.
//! It follows the light through the depth of the picture, and `LICENSE-APACHE` has its license.
//! `mod.rs` cuts the picture into other parts, which need a single dispatch.

/// Is how many pixels a group follows along a ray, as in `mod.rs`.
const LONG: u32 = 64u;
/// Is how many groups are in a row, as in `mod.rs`.
const ROW: u32 = 1024u;
/// Is how many pixels toward the sun can throw a shadow.
const REACH: u32 = 60u;
/// Is how many of the first ones throw a full shadow alone, because others only do so in groups of four.
const HARD: u32 = 4u;
/// Is how many of the last ones throw less and less of it.
const FADING: u32 = 8u;
/// Is how much two depths can differ on the same surface.
const EDGE: f32 = 0.02;
/// Is how sharp these shadows are for the softness that the sun of the game has.
const CONTRAST: f32 = 2.6;
/// Is farther away than anything that could throw a shadow.
const NOTHING: f32 = 1e10;

/// Has the same fields as `Sun` in `mod.rs`, which explains them.
struct Sun {
    middle: vec2<f32>,
    side: f32,
    near: f32,
    pixel: f32,
    thickness: f32,
    fade: vec2<f32>,
    count: u32,
    blocks: u32,
}

/// Has the same fields as `Block` in `mod.rs`.
struct Block {
    start: i32,
    first: i32,
    before: u32,
    way: u32,
}

@group(0) @binding(0) var<uniform> sun: Sun;
@group(0) @binding(1) var<storage, read> blocks: array<Block>;
@group(0) @binding(2) var depths: texture_depth_2d;
@group(0) @binding(3) var picture: texture_storage_2d<rgba8unorm, write>;

/// Has the depths along the ray of this group and of the next one, divided by how far the sun is.
var<workgroup> along: array<f32, 128>;

/// Returns the depth at a pixel, where nothing is outside of the picture.
fn depth_at(pixel: vec2<i32>) -> f32 {
    if any(pixel < vec2<i32>(0)) || any(pixel >= vec2<i32>(textureDimensions(depths))) {
        return 0.0;
    }
    return textureLoad(depths, pixel, 0);
}

/// Returns the number of the block to which a group belongs.
fn block_of(number: u32) -> u32 {
    var low = 0u;
    var high = sun.blocks;
    while high - low > 1u {
        let middle = (low + high) / 2u;
        if blocks[middle].before <= number {
            low = middle;
        } else {
            high = middle;
        }
    }
    return low;
}

/// Returns whether a ray is the one that draws a pixel, because several can meet it close to the sun.
///
/// This only depends on the pixel, so there is always exactly one.
/// `place` is where its middle is on the other axis, and `left` how far the sun is on that of the block.
fn draws(ray: i32, place: f32, left: f32, widest: f32, middle: f32, is_wide: bool) -> bool {
    let aside = place - middle;
    // Strips of both axes meet where these are the same.
    if left <= 0.0 || select(abs(aside) >= left, abs(aside) > left, is_wide) {
        return false;
    }
    return i32(floor(place + aside / left * (widest - left))) == ray;
}

@compute @workgroup_size(64, 1, 1)
fn shade(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) index: u32) {
    let number = group.x + group.y * ROW;
    if number >= sun.count {
        return;
    }
    let block = blocks[block_of(number)];
    let is_wide = (block.way & 1u) == 0u;
    let away = select(-1.0, 1.0, (block.way & 2u) != 0u);
    let middle = select(sun.middle.yx, sun.middle.xy, is_wide);
    // All rays of a block begin one pixel apart where they are farthest from each other.
    let last = f32(block.start + select(0, i32(LONG) - 1, away > 0.0)) + 0.5;
    let widest = away * (last - middle.x);
    let ray = block.first + i32(number - block.before);
    let aside = f32(ray) + 0.5;
    let slope = (aside - middle.y) / widest;
    // Shadows fall away from the sun, so each pixel looks toward it.
    let way = -away * sun.side;
    let begin = select(block.start + i32(LONG) - 1, block.start, way > 0.0);

    var own = vec2<i32>(0);
    var start = 0.0;
    var distance = 0.0;
    var is_drawn = false;
    for (var i = 0u; i < 2u; i++) {
        let step = index + i * LONG;
        let pixel = begin + i32(way) * i32(step);
        let left = away * (f32(pixel) + 0.5 - middle.x);
        let place = aside + slope * (left - widest);
        let here = vec2<i32>(pixel, i32(floor(place)));
        let next = here + vec2<i32>(0, select(-1, 1, fract(place) > 0.5));
        let depth = depth_at(select(here.yx, here, is_wide));
        let beside = depth_at(select(next.yx, next, is_wide));
        // Between two pixels of the same surface, the farther one counts so that none shades itself.
        let apart = abs(depth - beside);
        let shading = depth - select(apart, 0.0, apart > depth * EDGE);
        along[step] = select(NOTHING, shading / left, left > 0.0);
        if i == 0u {
            // A ray right between two pixels may have to draw the other one.
            let is_here = draws(ray, f32(here.y) + 0.5, left, widest, middle.y, is_wide);
            let is_next = draws(ray, f32(next.y) + 0.5, left, widest, middle.y, is_wide);
            let drawn = select(next, here, is_here);
            own = select(drawn.yx, drawn, is_wide);
            start = select(beside, depth, is_here);
            distance = left;
            is_drawn = is_here || is_next;
        }
    }
    workgroupBarrier();

    if !is_drawn || start <= 0.0 || start >= 1.0 {
        return;
    }
    let ahead = sun.near / start;
    let faded = saturate((ahead * sun.pixel - sun.fade.x) / (sun.fade.y - sun.fade.x));
    // All rays are parallel once their depth is divided by the distance to the sun in the picture.
    let window = max(ahead * (ahead - sun.thickness) / (sun.near * sun.thickness), 1.0 / (1.0 - start));
    let scale = min((distance - sun.side) / start, window) * distance;
    let base = start / distance * scale + 1.0;
    var hard = 1.0;
    for (var i = 0u; i < HARD; i++) {
        hard = min(hard, abs(base - along[index + 1u + i] * scale));
    }
    var soft = vec4<f32>(1.0);
    for (var i = HARD; i < REACH; i += 4u) {
        let at = index + 1u + i;
        let there = vec4<f32>(along[at], along[at + 1u], along[at + 2u], along[at + 3u]);
        let late = max(vec4<f32>(f32(i)) + vec4<f32>(1.0, 2.0, 3.0, 4.0) - f32(REACH - FADING), vec4<f32>(0.0));
        soft = min(soft, saturate(abs(base - there * scale)) + late * 0.75 / f32(FADING + 1u));
    }
    let lit = min(
        saturate(hard * CONTRAST + 1.0 - CONTRAST),
        dot(saturate(soft * CONTRAST + 1.0 - CONTRAST), vec4<f32>(0.25)),
    );
    textureStore(picture, own, vec4<f32>(mix(lit, 1.0, faded)));
}
