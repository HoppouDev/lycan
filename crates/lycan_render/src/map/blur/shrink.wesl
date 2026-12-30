//! Blurs a picture and halves its size.
//!
//! This is `framecopy_mips_cs.shader` of the game, which mixes colors as eyes see them.

@group(0) @binding(0) var larger: texture_2d<f32>;
@group(0) @binding(1) var smooth_sampler: sampler;
@group(0) @binding(2) var onto: texture_storage_2d<rgba16float, write>;

/// Is how many pixels on each side a group fills.
const TILE: u32 = 16u;
/// Is how many more pixels it reads at each edge.
const EDGE: u32 = 4u;
const READ: u32 = 24u;
/// Are the shares of a pixel and of its neighbors on one side, which are those of a Gaussian.
const SHARES = array<f32, 5>(70.0 / 256.0, 56.0 / 256.0, 28.0 / 256.0, 8.0 / 256.0, 1.0 / 256.0);

/// Have all pixels that a group reads, and then its rows once they are blurred.
var<workgroup> pixels: array<vec2<u32>, READ * READ>;
var<workgroup> rows: array<vec2<u32>, READ * TILE>;

fn packed(color: vec3<f32>) -> vec2<u32> {
    return vec2<u32>(pack2x16float(color.rg), pack2x16float(vec2<f32>(color.b, 0.0)));
}

fn unpacked(both: vec2<u32>) -> vec3<f32> {
    return vec3<f32>(unpack2x16float(both.x), unpack2x16float(both.y).x);
}

fn as_seen(color: vec3<f32>) -> vec3<f32> {
    let high = 1.055 * pow(color, vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(high, color * 12.92, color <= vec3<f32>(0.0031308));
}

fn as_light(color: vec3<f32>) -> vec3<f32> {
    let high = pow((max(color, vec3<f32>(0.0)) + 0.055) / 1.055, vec3<f32>(2.4));
    return select(high, color / 12.92, color <= vec3<f32>(0.04045));
}

@compute @workgroup_size(16, 16)
fn shrink(
    @builtin(workgroup_id) group: vec3<u32>,
    @builtin(local_invocation_id) local: vec3<u32>,
    @builtin(local_invocation_index) number: u32,
) {
    let size = textureDimensions(onto);
    let corner = vec2<i32>(group.xy * TILE) - i32(EDGE);
    // There are more pixels to read than calls in a group, so most take several.
    for (var i = number; i < READ * READ; i += TILE * TILE) {
        let at = vec2<f32>(corner + vec2<i32>(vec2<u32>(i % READ, i / READ))) + 0.5;
        let color = textureSampleLevel(larger, smooth_sampler, at / vec2<f32>(size), 0.0).rgb;
        pixels[i] = packed(as_seen(max(color, vec3<f32>(0.0))));
    }
    workgroupBarrier();
    for (var i = number; i < READ * TILE; i += TILE * TILE) {
        let at = i / TILE * READ + i % TILE + EDGE;
        var sum = unpacked(pixels[at]) * SHARES[0];
        for (var away = 1u; away <= EDGE; away++) {
            sum += (unpacked(pixels[at - away]) + unpacked(pixels[at + away])) * SHARES[away];
        }
        rows[i] = packed(sum);
    }
    workgroupBarrier();
    let at = (local.y + EDGE) * TILE + local.x;
    var sum = unpacked(rows[at]) * SHARES[0];
    for (var away = 1u; away <= EDGE; away++) {
        sum += (unpacked(rows[at - away * TILE]) + unpacked(rows[at + away * TILE])) * SHARES[away];
    }
    let pixel = group.xy * TILE + local.xy;
    if all(pixel < size) {
        textureStore(onto, pixel, vec4<f32>(min(as_light(sum), vec3<f32>(65504.0)), 1.0));
    }
}
