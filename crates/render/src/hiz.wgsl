// Depth pyramid for occlusion culling: level k holds, per 2^k × 2^k block of
// pixels, the farthest depth (reversed Z: the smallest value). Level 1 is
// built from the depth buffer, each further level from the one before. With
// odd sizes the last texel of a row or column also takes the leftover one.

@group(0) @binding(0) var depth_tex: texture_depth_2d;
@group(0) @binding(1) var<storage, read_write> hiz: array<f32>;
@group(0) @binding(2) var<uniform> level: Level;

struct Level {
    src_offset: u32,
    src_width: u32,
    src_height: u32,
    dst_offset: u32,
    dst_width: u32,
    dst_height: u32,
    _pad0: u32,
    _pad1: u32,
}

// Source texels covered by destination texel `t`, inclusive.
fn footprint(t: vec2<u32>) -> vec4<u32> {
    let first = 2u * t;
    let odd_x = t.x == level.dst_width - 1u && (level.src_width & 1u) == 1u;
    let odd_y = t.y == level.dst_height - 1u && (level.src_height & 1u) == 1u;
    let last = first + vec2(select(1u, 2u, odd_x), select(1u, 2u, odd_y));
    let limit = vec2(level.src_width, level.src_height) - 1u;
    return vec4(first, min(last, limit));
}

@compute @workgroup_size(8, 8)
fn hiz_from_depth(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= level.dst_width || gid.y >= level.dst_height {
        return;
    }
    let f = footprint(gid.xy);
    var farthest = 1.0;
    for (var y = f.y; y <= f.w; y++) {
        for (var x = f.x; x <= f.z; x++) {
            farthest = min(farthest, textureLoad(depth_tex, vec2(x, y), 0));
        }
    }
    hiz[level.dst_offset + gid.y * level.dst_width + gid.x] = farthest;
}

@compute @workgroup_size(8, 8)
fn hiz_reduce(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= level.dst_width || gid.y >= level.dst_height {
        return;
    }
    let f = footprint(gid.xy);
    var farthest = 1.0;
    for (var y = f.y; y <= f.w; y++) {
        for (var x = f.x; x <= f.z; x++) {
            farthest = min(farthest, hiz[level.src_offset + y * level.src_width + x]);
        }
    }
    hiz[level.dst_offset + gid.y * level.dst_width + gid.x] = farthest;
}
